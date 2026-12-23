use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::config::{get_config_dir, save_config_to, Config};
use crate::net::adapter::{get_network_adapters, is_relevant_adapter, is_vpn_tunnel_adapter};
use crate::net::process::{
    block_program_network, get_active_network_pids, get_foreground_process_info, get_process_info,
    get_process_io, is_critical_process_name, kill_process_by_pid, list_all_pids_for_names,
    matches_process_target, resolve_known_exes_for_app_name, unblock_program_network,
};
use crate::storage::{
    archive_day_to, current_epoch_seconds, load_state_from, save_state_to, DayState,
};
use crate::utils::format_speed;

#[derive(Debug, Clone)]
pub struct NetworkStats {
    pub date: String,
    pub bytes_total: u64,
    pub bytes_sent: u64,
    pub bytes_recv: u64,
    pub mb_total: f64,
    pub mb_sent: f64,
    pub mb_recv: f64,
    pub speed_up: f64,
    pub speed_down: f64,
    pub speed_up_str: String,
    pub speed_down_str: String,
    pub active_adapter: String,
}

#[derive(Debug, Clone)]
pub struct AppUsageInfo {
    pub name: String,
    pub day_mb: f64,
    pub day_str: String,
    pub speed: f64,
    pub speed_str: String,
    pub is_active: bool,
    pub percent: f64,
    pub pids: Vec<u32>,
    pub exes: Vec<String>,
    pub paths: Vec<String>,
    pub is_critical: bool,
    pub is_blocked: bool,
    pub is_net_cut: bool,
    pub is_auto_cut: bool,
    pub is_auto_cut_enabled: bool,
    pub auto_cut_status: String,
    pub total_count: usize,
}

#[derive(Debug, Clone)]
pub struct AlertData {
    pub pid: u32,
    pub name: String,
    pub exe: String,
    pub mb_downloaded: f64,
    pub threshold_mb: u64,
    pub duration_sec: u64,
    pub speed: f64,
    pub speed_str: String,
    pub is_critical: bool,
    pub is_svchost: bool,
    pub timestamp: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoCutOp {
    Cut(String, Vec<String>),
    Restore(String),
}

#[derive(Default, serde::Serialize)]
pub struct AutoCutTarget {
    pub name: String,
    pub exes: BTreeSet<String>,
    pub running: bool,
    pub selected: bool,
    #[serde(skip)]
    paths: BTreeSet<String>,
}

pub fn app_names_match(a: &str, b: &str) -> bool {
    let al = a.trim().to_lowercase();
    let bl = b.trim().to_lowercase();
    if al.is_empty() || bl.is_empty() {
        return false;
    }
    if al == bl {
        return true;
    }
    let exes_a = resolve_known_exes_for_app_name(&al);
    if exes_a.is_empty() {
        return false;
    }
    let exes_b = resolve_known_exes_for_app_name(&bl);
    exes_a.iter().any(|ea| exes_b.iter().any(|eb| ea == eb))
}

pub struct NetworkTracker {
    pub config: Config,
    pub data_dir: PathBuf,
    pub today_date: String,
    pub today_sent: u64,
    pub today_recv: u64,
    pub speed_up: f64,
    pub speed_down: f64,
    pub active_adapter: String,

    pub app_day_bytes: HashMap<String, u64>,
    pub app_live_speeds: HashMap<String, f64>,
    pub app_active_pids: HashMap<String, HashSet<u32>>,
    pub app_active_exes: HashMap<String, HashSet<String>>,
    pub app_active_paths: HashMap<String, HashSet<String>>,
    /// Session-wide inventory for Auto-Cut, independent of today's traffic and the overview limit.
    pub running_app_names: HashMap<String, String>,
    pub last_proc_io: HashMap<u32, (u64, u64)>,
    pub pid_est_recv_total: HashMap<u32, u64>,
    pub name_cache: HashMap<String, String>,
    pub path_cache: HashMap<String, String>,
    pub proc_info_cache: HashMap<u32, (String, String, String)>,

    pub proc_recent_history: HashMap<u32, VecDeque<(Instant, u64)>>,
    pub snoozed_alerts: HashMap<String, Instant>,
    pub active_alerts: HashMap<u32, AlertData>,

    pub last_adapter_io: HashMap<u64, (u64, u64)>,
    pub last_poll_time: Instant,

    pub blocked_apps: HashSet<String>,
    pub blocked_exes: HashSet<String>,
    pub blocked_app_exes: HashMap<String, HashSet<String>>,
    pub cut_network_apps: HashSet<String>,
    pub cut_network_paths: HashSet<String>,
    pub app_last_active_time: HashMap<String, Instant>,
    pub auto_cut_active_apps: HashSet<String>,
}

fn local_date() -> String {
    let date = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02}", date.wYear, date.wMonth, date.wDay)
}

impl NetworkTracker {
    pub fn new(config: Config) -> Self {
        Self::with_data_dir(config, get_config_dir())
    }

    pub fn with_data_dir(config: Config, data_dir: PathBuf) -> Self {
        let today = local_date();
        let blocked_app_exes: HashMap<String, HashSet<String>> = config
            .blocked_app_exes
            .iter()
            .map(|(app, exes)| {
                (
                    app.to_lowercase(),
                    exes.iter().map(|e| e.to_lowercase()).collect(),
                )
            })
            .collect();
        let mut tracker = Self {
            blocked_apps: config.blocked_apps.iter().cloned().collect(),
            blocked_exes: config
                .blocked_exes
                .iter()
                .map(|e| e.to_lowercase())
                .collect(),
            blocked_app_exes,
            cut_network_apps: config.cut_network_apps.iter().cloned().collect(),
            cut_network_paths: config.cut_network_paths.iter().cloned().collect(),
            auto_cut_active_apps: config.auto_cut_active_apps.iter().cloned().collect(),
            config,
            data_dir,
            today_date: today,
            today_sent: 0,
            today_recv: 0,
            speed_up: 0.0,
            speed_down: 0.0,
            active_adapter: "None".to_string(),
            app_day_bytes: HashMap::new(),
            app_live_speeds: HashMap::new(),
            app_active_pids: HashMap::new(),
            app_active_exes: HashMap::new(),
            app_active_paths: HashMap::new(),
            running_app_names: HashMap::new(),
            last_proc_io: HashMap::new(),
            pid_est_recv_total: HashMap::new(),
            name_cache: HashMap::new(),
            path_cache: HashMap::new(),
            proc_info_cache: HashMap::new(),
            proc_recent_history: HashMap::new(),
            snoozed_alerts: HashMap::new(),
            active_alerts: HashMap::new(),
            last_adapter_io: HashMap::new(),
            last_poll_time: Instant::now(),
            app_last_active_time: HashMap::new(),
        };

        tracker.load_initial_state();
        tracker
    }

    pub fn save_config(&self) {
        let _ = save_config_to(&self.config, &self.data_dir);
    }

    pub fn restore_all_auto_cut_apps(&mut self) {
        if self.auto_cut_active_apps.is_empty() {
            return;
        }
        let apps: Vec<String> = self.auto_cut_active_apps.iter().cloned().collect();
        for app in apps {
            let (ok, _) = self.restore_app_network(&app);
            if ok {
                self.auto_cut_active_apps.remove(&app);
            }
        }
        self.config.auto_cut_active_apps = self.auto_cut_active_apps.iter().cloned().collect();
        self.save_config();
    }

    fn load_initial_state(&mut self) {
        if let Some(state) = load_state_from(&self.data_dir) {
            if state.date == self.today_date {
                self.today_sent = state.today_sent;
                self.today_recv = state.today_recv;
                self.app_day_bytes = state.apps;
            } else if !state.date.is_empty() && (state.today_sent > 0 || state.today_recv > 0) {
                archive_day_to(
                    &self.data_dir,
                    &state.date,
                    state.today_sent,
                    state.today_recv,
                );
            }
        }
    }

    pub fn save_state(&self) {
        let state = DayState {
            date: self.today_date.clone(),
            today_sent: self.today_sent,
            today_recv: self.today_recv,
            apps: self.app_day_bytes.clone(),
            updated_at: current_epoch_seconds(),
        };
        save_state_to(&state, &self.data_dir);
    }

    pub fn reset_today(&mut self) {
        self.today_sent = 0;
        self.today_recv = 0;
        self.speed_up = 0.0;
        self.speed_down = 0.0;
        self.app_day_bytes.clear();
        self.app_live_speeds.clear();
        self.last_proc_io.clear();
        self.pid_est_recv_total.clear();
        self.proc_recent_history.clear();
        self.active_alerts.clear();
        self.save_state();
    }

    pub fn update_cycle(&mut self) -> Vec<AlertData> {
        let now_instant = Instant::now();
        let elapsed = now_instant
            .duration_since(self.last_poll_time)
            .as_secs_f64()
            .max(0.2);
        self.last_poll_time = now_instant;

        let current_date = local_date();

        // Check midnight rollover
        if current_date != self.today_date {
            archive_day_to(
                &self.data_dir,
                &self.today_date,
                self.today_sent,
                self.today_recv,
            );
            self.today_date = current_date;
            self.today_sent = 0;
            self.today_recv = 0;
            self.app_day_bytes.clear();
            self.app_live_speeds.clear();
            self.last_proc_io.clear();
            self.pid_est_recv_total.clear();
            self.proc_recent_history.clear();
            self.active_alerts.clear();
            self.save_state();
        }

        // Enforce blocked apps (kills respawns)
        self.enforce_blocked_apps();

        // 1. Adapter network I/O (keyed by unique InterfaceLuid, avoiding VPN double-counting)
        let adapters = get_network_adapters();
        let has_physical_up = adapters.iter().any(|a| {
            a.is_up
                && a.is_hardware
                && is_relevant_adapter(
                    &a.name,
                    &a.description,
                    a.is_hardware,
                    a.is_filter,
                    "physical",
                )
        });

        let mut total_d_sent = 0u64;
        let mut total_d_recv = 0u64;
        let mut active_candidate = String::new();
        let mut first_up_adapter = String::new();
        let mut max_traffic = 0u64;

        for adapter in &adapters {
            if !is_relevant_adapter(
                &adapter.name,
                &adapter.description,
                adapter.is_hardware,
                adapter.is_filter,
                &self.config.track_mode,
            ) {
                continue;
            }
            if !adapter.is_up {
                continue;
            }
            // In "all" mode, avoid 2x double-counting VPN tunnel overlays when a physical NIC is already counted
            if has_physical_up
                && is_vpn_tunnel_adapter(&adapter.name, &adapter.description, adapter.is_hardware)
            {
                continue;
            }

            if first_up_adapter.is_empty() {
                first_up_adapter = adapter.name.clone();
            }

            if let Some(&(last_sent, last_recv)) = self.last_adapter_io.get(&adapter.luid) {
                let d_sent = adapter.bytes_sent.saturating_sub(last_sent);
                let d_recv = adapter.bytes_recv.saturating_sub(last_recv);

                total_d_sent += d_sent;
                total_d_recv += d_recv;

                let traffic = d_sent + d_recv;
                if traffic > max_traffic {
                    max_traffic = traffic;
                    active_candidate = adapter.name.clone();
                }
            }

            self.last_adapter_io
                .insert(adapter.luid, (adapter.bytes_sent, adapter.bytes_recv));
        }

        self.today_sent += total_d_sent;
        self.today_recv += total_d_recv;
        self.speed_up = (total_d_sent as f64) / elapsed;
        self.speed_down = (total_d_recv as f64) / elapsed;

        if !active_candidate.is_empty() {
            self.active_adapter = active_candidate;
        } else if first_up_adapter.is_empty() {
            self.active_adapter = "None".to_string();
        } else if self.active_adapter == "None" {
            self.active_adapter = first_up_adapter;
        }

        // 2. Per-process network I/O
        let net_pids = get_active_network_pids();
        let mut current_proc_io: HashMap<u32, (u64, u64)> = HashMap::new();
        let mut app_deltas: HashMap<String, u64> = HashMap::new();
        let mut pid_read_deltas: Vec<(u32, String, String, u64)> = Vec::new();
        let mut current_app_pids: HashMap<String, HashSet<u32>> = HashMap::new();
        let mut current_app_exes: HashMap<String, HashSet<String>> = HashMap::new();
        let mut current_app_paths: HashMap<String, HashSet<String>> = HashMap::new();

        for &pid in &net_pids {
            if pid == 0 {
                continue;
            }
            let (app_name, proc_exe, proc_path) =
                if let Some(cached) = self.proc_info_cache.get(&pid) {
                    cached.clone()
                } else {
                    let info = get_process_info(pid, &mut self.name_cache, &mut self.path_cache);
                    self.proc_info_cache.insert(pid, info.clone());
                    info
                };

            current_app_pids
                .entry(app_name.clone())
                .or_default()
                .insert(pid);
            current_app_exes
                .entry(app_name.clone())
                .or_default()
                .insert(proc_exe.clone());
            if !proc_path.is_empty() {
                current_app_paths
                    .entry(app_name.clone())
                    .or_default()
                    .insert(proc_path);
            }

            // If this application's network is cut, its internet traffic is blocked by Windows Firewall.
            // Any GetProcessIoCounters delta is purely local disk reads/writes/IPC,
            // NOT internet bandwidth. Skip attributing bytes or triggering alerts!
            if self.is_app_network_cut(&app_name) {
                continue;
            }

            if let Some((read_bytes, write_bytes)) = get_process_io(pid) {
                current_proc_io.insert(pid, (read_bytes, write_bytes));

                if let Some(&(last_read, last_write)) = self.last_proc_io.get(&pid) {
                    let d_read = read_bytes.saturating_sub(last_read);
                    let d_write = write_bytes.saturating_sub(last_write);
                    let d_total = d_read.saturating_add(d_write);
                    if d_total > 0 {
                        *app_deltas.entry(app_name.clone()).or_insert(0) += d_total;
                    }
                    pid_read_deltas.push((pid, app_name, proc_exe, d_read));
                } else {
                    pid_read_deltas.push((pid, app_name, proc_exe, 0));
                }
            }
        }

        // Evaluate heavy-download alerts using network-scaled download bytes (never raw local disk I/O!)
        let newly_triggered_alerts = self.record_network_scaled_downloads_and_alerts(
            now_instant,
            total_d_recv,
            &pid_read_deltas,
        );

        self.last_proc_io = current_proc_io;

        // Clean dead PIDs
        self.proc_recent_history
            .retain(|pid, _| net_pids.contains(pid));
        self.pid_est_recv_total
            .retain(|pid, _| net_pids.contains(pid));
        self.active_alerts.retain(|pid, _| net_pids.contains(pid));
        self.proc_info_cache.retain(|pid, _| net_pids.contains(pid));

        // Update application data
        self.app_active_pids = current_app_pids;
        self.app_active_exes = current_app_exes;
        self.app_active_paths = current_app_paths;

        for speed in self.app_live_speeds.values_mut() {
            *speed = 0.0;
        }

        // Normalize process deltas against actual physical network adapter traffic.
        // GetProcessIoCounters includes all local disk reads/writes and file caching.
        // If no physical network traffic occurred, any process I/O is local file operations.
        // If sum of app_deltas exceeds physical traffic, scale down proportionally to match physical traffic.
        let total_adapter_traffic = total_d_sent + total_d_recv;
        let sum_app_deltas: u64 = app_deltas.values().sum();
        if total_adapter_traffic == 0 {
            app_deltas.clear();
        } else if sum_app_deltas > total_adapter_traffic {
            let scale = (total_adapter_traffic as f64) / (sum_app_deltas as f64);
            for d in app_deltas.values_mut() {
                *d = ((*d as f64) * scale).round() as u64;
            }
        }

        for (app, d_bytes) in app_deltas {
            if !self.is_app_network_cut(&app) {
                *self.app_day_bytes.entry(app.clone()).or_insert(0) += d_bytes;
                self.app_live_speeds.insert(app, (d_bytes as f64) / elapsed);
            }
        }

        // Guarantee all cut network apps always have exactly 0.0 live speed
        for cut_app in &self.cut_network_apps {
            self.app_live_speeds.insert(cut_app.clone(), 0.0);
        }

        newly_triggered_alerts
    }

    pub fn record_network_scaled_downloads_and_alerts(
        &mut self,
        now_instant: Instant,
        total_adapter_recv: u64,
        pid_read_deltas: &[(u32, String, String, u64)],
    ) -> Vec<AlertData> {
        let mut newly_triggered_alerts = Vec::new();
        let window_sec = Duration::from_secs(self.config.heavy_download_window_sec);
        let threshold_bytes = self.config.heavy_download_threshold_mb * 1024 * 1024;
        let alert_enabled = self.config.heavy_download_alert_enabled;

        let sum_read_deltas: u64 = pid_read_deltas.iter().map(|(_, _, _, d)| *d).sum();

        for (pid, app_name, proc_exe, raw_read_delta) in pid_read_deltas {
            let est_recv_delta = if total_adapter_recv == 0 || *raw_read_delta == 0 {
                0u64
            } else if sum_read_deltas > total_adapter_recv {
                ((*raw_read_delta as f64) * (total_adapter_recv as f64) / (sum_read_deltas as f64))
                    .round() as u64
            } else {
                (*raw_read_delta).min(total_adapter_recv)
            };

            let total_est = self.pid_est_recv_total.entry(*pid).or_insert(0);
            *total_est = total_est.saturating_add(est_recv_delta);
            let current_est_total = *total_est;

            let history = self.proc_recent_history.entry(*pid).or_default();
            history.push_back((now_instant, current_est_total));

            while history.len() > 1
                && now_instant.duration_since(history.front().unwrap().0) > window_sec
            {
                history.pop_front();
            }

            if history.len() >= 2 && alert_enabled && total_adapter_recv > 0 {
                let (oldest_t, oldest_b) = history.front().unwrap();
                let dl_in_window = current_est_total.saturating_sub(*oldest_b);
                let dur = now_instant.duration_since(*oldest_t).as_secs_f64().max(1.0);

                if dl_in_window >= threshold_bytes {
                    let pid_key = pid.to_string();
                    let is_snoozed = self
                        .snoozed_alerts
                        .get(&pid_key)
                        .is_some_and(|&until| now_instant < until)
                        || self
                            .snoozed_alerts
                            .get(app_name)
                            .is_some_and(|&until| now_instant < until);

                    if !is_snoozed {
                        let speed = (dl_in_window as f64) / dur;
                        let lower_exe = proc_exe.to_lowercase();
                        let is_critical = is_critical_process_name(proc_exe)
                            || is_critical_process_name(app_name);
                        let is_svchost = lower_exe.contains("svchost");

                        let alert = AlertData {
                            pid: *pid,
                            name: app_name.clone(),
                            exe: proc_exe.clone(),
                            mb_downloaded: (dl_in_window as f64) / (1024.0 * 1024.0),
                            threshold_mb: self.config.heavy_download_threshold_mb,
                            duration_sec: dur.round() as u64,
                            speed,
                            speed_str: format_speed(speed),
                            is_critical,
                            is_svchost,
                            timestamp: current_epoch_seconds(),
                        };

                        self.active_alerts.insert(*pid, alert.clone());
                        // Temporarily snooze for 20 seconds to prevent alert flooding
                        self.snoozed_alerts
                            .insert(pid_key, now_instant + Duration::from_secs(20));
                        newly_triggered_alerts.push(alert);
                    }
                }
            }
        }

        newly_triggered_alerts
    }

    pub fn enforce_blocked_apps(&mut self) {
        if self.blocked_apps.is_empty() && self.blocked_exes.is_empty() {
            return;
        }

        let targets: Vec<String> = self.blocked_apps.iter().cloned().collect();
        let exes: Vec<String> = self.blocked_exes.iter().cloned().collect();
        let to_kill = list_all_pids_for_names(&targets, &exes);

        for (pid, exe) in to_kill {
            let _ = kill_process_by_pid(pid, &exe);
        }
    }

    pub fn kill_process(&mut self, pid: u32) -> (bool, String) {
        let exe = self
            .active_alerts
            .get(&pid)
            .map(|a| a.exe.clone())
            .or_else(|| self.proc_info_cache.get(&pid).map(|(_, e, _)| e.clone()))
            .unwrap_or_else(|| {
                let (_, e, _) = get_process_info(pid, &mut self.name_cache, &mut self.path_cache);
                e
            });
        let (ok, msg) = kill_process_by_pid(pid, &exe);
        if ok {
            self.active_alerts.remove(&pid);
        }
        (ok, msg)
    }

    pub fn kill_app(&mut self, app_name: &str) -> (bool, String) {
        if is_critical_process_name(app_name) {
            return (
                false,
                format!(
                    "Cannot stop {}: Critical Windows/BandPill process.",
                    app_name
                ),
            );
        }

        let pids = self
            .app_active_pids
            .get(app_name)
            .cloned()
            .unwrap_or_default();
        let exes = self
            .app_active_exes
            .get(app_name)
            .cloned()
            .unwrap_or_default();

        if exes.iter().any(|e| is_critical_process_name(e)) {
            return (
                false,
                format!(
                    "Cannot stop {}: Critical Windows/BandPill process.",
                    app_name
                ),
            );
        }

        let targets = vec![app_name.to_string()];
        let exes_vec: Vec<String> = exes.into_iter().collect();

        let mut pids_to_kill = pids;
        if pids_to_kill.is_empty() {
            let found = list_all_pids_for_names(&targets, &exes_vec);
            for (p, _) in found {
                pids_to_kill.insert(p);
            }
        }

        if pids_to_kill.is_empty() {
            return (false, format!("No active process found for {}.", app_name));
        }

        let mut killed_pids = Vec::new();
        let mut last_err = String::new();

        for pid in pids_to_kill {
            let (ok, msg) = self.kill_process(pid);
            if ok {
                killed_pids.push(pid);
            } else {
                last_err = msg;
            }
        }

        self.app_live_speeds.insert(app_name.to_string(), 0.0);
        self.app_active_pids.remove(app_name);

        if !killed_pids.is_empty() {
            let pid_strs: Vec<String> = killed_pids.iter().map(|p| p.to_string()).collect();
            (
                true,
                format!(
                    "Successfully stopped {} (PID {}).",
                    app_name,
                    pid_strs.join(", ")
                ),
            )
        } else if !last_err.is_empty() {
            (false, last_err)
        } else {
            (false, format!("Could not stop {}.", app_name))
        }
    }

    fn sync_blocked_config(&mut self) {
        self.config.blocked_apps = self.blocked_apps.iter().cloned().collect();
        self.config.blocked_exes = self.blocked_exes.iter().cloned().collect();
        self.config.blocked_app_exes = self
            .blocked_app_exes
            .iter()
            .map(|(k, v)| (k.clone(), v.iter().cloned().collect()))
            .collect();
        self.save_config();
    }

    pub fn stop_and_block_app(&mut self, app_name: &str) -> (bool, String) {
        if is_critical_process_name(app_name) {
            return (
                false,
                format!(
                    "Cannot block {}: Critical Windows/BandPill process.",
                    app_name
                ),
            );
        }

        let mut associated_exes: HashSet<String> = HashSet::new();
        if let Some(exes) = self.app_active_exes.get(app_name) {
            for exe in exes {
                if is_critical_process_name(exe) {
                    return (
                        false,
                        format!(
                            "Cannot block {}: Critical Windows/BandPill process.",
                            app_name
                        ),
                    );
                }
                associated_exes.insert(exe.to_lowercase());
            }
        }
        for known in resolve_known_exes_for_app_name(app_name) {
            if !is_critical_process_name(&known) {
                associated_exes.insert(known.to_lowercase());
            }
        }

        let _ = self.kill_app(app_name);

        let lower_app = app_name.to_lowercase();
        self.blocked_apps.insert(app_name.to_string());
        let entry = self.blocked_app_exes.entry(lower_app).or_default();
        for exe in associated_exes {
            self.blocked_exes.insert(exe.clone());
            entry.insert(exe);
        }

        self.sync_blocked_config();
        self.enforce_blocked_apps();
        (
            true,
            format!("Stopped & Blocked {}. Prevented from reopening.", app_name),
        )
    }

    pub fn unblock_app(&mut self, app_name: &str) -> (bool, String) {
        let lower_app = app_name.to_lowercase();
        self.blocked_apps.retain(|a| a.to_lowercase() != lower_app);

        let mut candidate_exes: HashSet<String> = HashSet::new();
        if let Some(recorded) = self.blocked_app_exes.remove(&lower_app) {
            candidate_exes.extend(recorded);
        }
        if let Some(exes) = self.app_active_exes.get(app_name) {
            for exe in exes {
                candidate_exes.insert(exe.to_lowercase());
            }
        }
        for known in resolve_known_exes_for_app_name(app_name) {
            candidate_exes.insert(known.to_lowercase());
        }
        // Handle legacy configs that lacked blocked_app_exes
        for exe in &self.blocked_exes {
            let stem = exe.strip_suffix(".exe").unwrap_or(exe);
            if exe == &lower_app || stem == lower_app {
                candidate_exes.insert(exe.clone());
            }
        }

        // Preserve any exe still owned by another remaining blocked app
        let still_needed: HashSet<String> = self
            .blocked_app_exes
            .values()
            .flat_map(|s| s.iter().cloned())
            .collect();

        for exe in candidate_exes {
            if !still_needed.contains(&exe) {
                self.blocked_exes.remove(&exe);
            }
        }

        // If no blocked apps remain at all, ensure blocked_exes is completely clean
        if self.blocked_apps.is_empty() {
            self.blocked_exes.clear();
            self.blocked_app_exes.clear();
        }

        self.sync_blocked_config();

        (
            true,
            format!("Unblocked {}. It can now run normally.", app_name),
        )
    }

    pub fn unblock_all_apps(&mut self) {
        self.blocked_apps.clear();
        self.blocked_exes.clear();
        self.blocked_app_exes.clear();
        self.sync_blocked_config();
    }

    pub fn is_app_blocked(&self, app_name: &str) -> bool {
        let lower = app_name.to_lowercase();
        self.blocked_apps.iter().any(|a| a.to_lowercase() == lower)
    }

    pub fn resolve_app_paths(&self, app_name: &str) -> Vec<String> {
        let mut paths = HashSet::new();

        // 1. Check known active paths
        if let Some(p_set) = self.app_active_paths.get(app_name) {
            for p in p_set {
                if !p.is_empty() {
                    paths.insert(p.clone());
                }
            }
        }

        // An exact live path takes precedence over a cached executable with the
        // same file name. Never include partial matches such as Code and Encode.
        if paths.is_empty() {
            let names = [app_name.to_owned()];
            let exes: Vec<_> = self
                .app_active_exes
                .get(app_name)
                .into_iter()
                .flatten()
                .cloned()
                .collect();
            for (exe, path) in &self.path_cache {
                if !path.is_empty() && matches_process_target(exe, &names, &exes) {
                    paths.insert(path.clone());
                }
            }
            if paths.is_empty() {
                for (pid, expected) in list_all_pids_for_names(&names, &exes) {
                    let (_, exe, path) =
                        get_process_info(pid, &mut HashMap::new(), &mut HashMap::new());
                    if !path.is_empty() && exe.eq_ignore_ascii_case(&expected) {
                        paths.insert(path);
                    }
                }
            }
        }
        paths.into_iter().collect()
    }

    pub fn apply_cut_result(
        &mut self,
        app_name: &str,
        paths: Vec<String>,
        is_auto: bool,
        ok: bool,
    ) {
        if ok {
            self.cut_network_apps.insert(app_name.to_string());
            for p in paths {
                self.cut_network_paths.insert(p);
            }
            if is_auto {
                self.auto_cut_active_apps.insert(app_name.to_string());
            }
            self.config.cut_network_apps = self.cut_network_apps.iter().cloned().collect();
            self.config.cut_network_paths = self.cut_network_paths.iter().cloned().collect();
            self.config.auto_cut_active_apps = self.auto_cut_active_apps.iter().cloned().collect();
            self.save_config();

            // Zero out live speed immediately for matching app names
            let matching_keys: Vec<String> = self
                .app_live_speeds
                .keys()
                .filter(|k| app_names_match(k, app_name))
                .cloned()
                .collect();
            for k in matching_keys {
                self.app_live_speeds.insert(k, 0.0);
            }
            self.app_live_speeds.insert(app_name.to_string(), 0.0);
            self.active_alerts
                .retain(|_, a| !app_names_match(&a.name, app_name));
        }
    }

    pub fn cut_app_network(&mut self, app_name: &str) -> (bool, String) {
        let paths = self.resolve_app_paths(app_name);

        if paths.is_empty() {
            return (
                false,
                format!(
                    "Cannot cut network for {}: No executable path identified.",
                    app_name
                ),
            );
        }

        let (ok, msg) = block_program_network(&paths, app_name);
        self.apply_cut_result(app_name, paths, false, ok);
        (ok, msg)
    }

    pub fn matching_cut_rule_names(&self, app_name: &str) -> Vec<String> {
        let mut rules: Vec<String> = self
            .cut_network_apps
            .iter()
            .filter(|a| app_names_match(a, app_name))
            .cloned()
            .collect();
        for a in &self.auto_cut_active_apps {
            if app_names_match(a, app_name) && !rules.contains(a) {
                rules.push(a.clone());
            }
        }
        if rules.is_empty() {
            rules.push(app_name.to_string());
        }
        rules
    }

    pub fn apply_restore_result(&mut self, app_name: &str, ok: bool) {
        if ok {
            self.cut_network_apps
                .retain(|a| !app_names_match(a, app_name));
            self.auto_cut_active_apps
                .retain(|a| !app_names_match(a, app_name));
            if self.cut_network_apps.is_empty() {
                self.cut_network_paths.clear();
            } else {
                for path in self.resolve_app_paths(app_name) {
                    self.cut_network_paths.remove(&path);
                }
            }
            self.config.cut_network_apps = self.cut_network_apps.iter().cloned().collect();
            self.config.cut_network_paths = self.cut_network_paths.iter().cloned().collect();
            self.config.auto_cut_active_apps = self.auto_cut_active_apps.iter().cloned().collect();
            self.save_config();
        }
    }

    pub fn restore_app_network(&mut self, app_name: &str) -> (bool, String) {
        let rule_names = self.matching_cut_rule_names(app_name);
        let mut all_ok = true;
        let mut last_msg = format!("Restored internet connection for {}.", app_name);
        for rule_app in &rule_names {
            let (ok, msg) = unblock_program_network(rule_app);
            if !ok {
                all_ok = false;
                last_msg = msg;
            }
        }
        self.apply_restore_result(app_name, all_ok);
        (all_ok, last_msg)
    }

    pub fn is_app_network_cut(&self, app_name: &str) -> bool {
        self.cut_network_apps
            .iter()
            .any(|a| app_names_match(a, app_name))
    }

    pub fn auto_cut_targets(&self) -> Vec<AutoCutTarget> {
        let mut apps = HashMap::<String, AutoCutTarget>::new();
        let mut add = |name: &str, path: &str| {
            if name.trim().is_empty()
                || is_critical_process_name(name)
                || is_critical_process_name(path)
                || self
                    .app_active_exes
                    .get(name)
                    .is_some_and(|exes| exes.iter().any(|exe| is_critical_process_name(exe)))
            {
                return;
            }
            let app = apps
                .entry(name.to_lowercase())
                .or_insert_with(|| AutoCutTarget {
                    name: name.to_owned(),
                    running: true,
                    ..Default::default()
                });
            if !path.is_empty() {
                app.paths.insert(path.to_owned());
                if let Some(exe) = std::path::Path::new(path).file_name() {
                    app.exes.insert(exe.to_string_lossy().into_owned());
                }
            }
            if let Some(exes) = self.app_active_exes.get(name) {
                app.exes.extend(exes.iter().cloned());
            }
        };
        // Include apps with no sockets as well as network apps detected between process scans.
        for (path, name) in &self.running_app_names {
            add(name, path);
        }
        for (name, pids) in &self.app_active_pids {
            if pids.is_empty() {
                continue;
            }
            if let Some(paths) = self.app_active_paths.get(name) {
                for path in paths {
                    add(name, path);
                }
            } else {
                add(name, "");
            }
        }

        let mut targets: Vec<_> = apps.into_values().collect();
        for saved in &self.config.auto_cut_inactive_apps {
            if let Some(app) = targets
                .iter_mut()
                .find(|app| app_names_match(saved, &app.name))
            {
                app.selected = true;
            } else {
                // Keep closed apps removable, without mixing them into the running list.
                targets.push(AutoCutTarget {
                    name: saved.clone(),
                    selected: true,
                    ..Default::default()
                });
            }
        }
        targets.sort_by_cached_key(|app| app.name.to_lowercase());
        targets
    }

    pub fn is_app_auto_cut_enabled(&self, app_name: &str) -> bool {
        self.config
            .auto_cut_inactive_apps
            .iter()
            .any(|a| app_names_match(a, app_name))
    }

    pub fn toggle_auto_cut_app(&mut self, app_name: &str) -> (bool, String) {
        let exists = self
            .config
            .auto_cut_inactive_apps
            .iter()
            .position(|a| app_names_match(a, app_name));

        if let Some(idx) = exists {
            let removed = self.config.auto_cut_inactive_apps.remove(idx);
            self.app_last_active_time.remove(&removed);
            let was_auto_cut = self
                .auto_cut_active_apps
                .iter()
                .any(|a| app_names_match(a, &removed) || app_names_match(a, app_name));
            if was_auto_cut {
                let _ = self.restore_app_network(&removed);
            }
            self.save_config();
            (false, format!("Removed {} from Auto-Cut list.", app_name))
        } else {
            self.config
                .auto_cut_inactive_apps
                .push(app_name.to_string());
            self.app_last_active_time
                .insert(app_name.to_string(), Instant::now());
            self.save_config();
            (
                true,
                format!(
                    "Added {} to Auto-Cut (cuts after {}s inactive).",
                    app_name, self.config.auto_cut_inactive_sec
                ),
            )
        }
    }

    pub fn set_auto_cut_inactive_sec(&mut self, sec: u64) {
        self.config.auto_cut_inactive_sec = sec.clamp(5, 3600);
        self.save_config();
    }

    pub fn toggle_auto_cut_master(&mut self, enabled: bool) {
        self.config.auto_cut_enabled = enabled;
        self.save_config();
        if !enabled {
            self.app_last_active_time.clear();
            self.restore_all_auto_cut_apps();
        }
    }

    /// Computes pending Auto-Cut firewall operations without blocking the UI thread.
    pub fn plan_inactive_app_ops(&mut self) -> Vec<AutoCutOp> {
        if !self.config.auto_cut_enabled
            || self.config.auto_cut_inactive_apps.is_empty()
            || !crate::utils::is_admin()
        {
            return Vec::new();
        }

        let fg_info = get_foreground_process_info(&mut self.name_cache, &mut self.path_cache);
        self.plan_for_foreground(
            fg_info.as_ref().map(|(_, name, _)| name.as_str()),
            Instant::now(),
        )
    }

    fn plan_for_foreground(&mut self, foreground: Option<&str>, now: Instant) -> Vec<AutoCutOp> {
        let mut ops = Vec::new();
        let threshold = Duration::from_secs(self.config.auto_cut_inactive_sec.max(5));
        let targets = self.auto_cut_targets();

        for target in self.config.auto_cut_inactive_apps.clone() {
            if foreground.is_some_and(|name| app_names_match(name, &target)) {
                self.app_last_active_time.insert(target.clone(), now);
                // Only the successful firewall result can clear the saved auto-cut.
                // Keeping the entry allows a failed restore to be retried.
                if let Some(entry) = self
                    .auto_cut_active_apps
                    .iter()
                    .find(|a| app_names_match(a, &target))
                {
                    ops.push(AutoCutOp::Restore(entry.clone()));
                }
                continue;
            }

            let Some(app) = targets
                .iter()
                .find(|app| app.running && app_names_match(&app.name, &target))
            else {
                self.app_last_active_time.remove(&target);
                continue;
            };
            let last_active = self
                .app_last_active_time
                .entry(target.clone())
                .or_insert(now);
            if now.duration_since(*last_active) >= threshold && !self.is_app_network_cut(&target) {
                self.app_last_active_time.insert(target.clone(), now);
                // Use only the executable paths belonging to this live app. A partial
                // match in the historical path cache could affect an unrelated program.
                if !app.paths.is_empty() {
                    ops.push(AutoCutOp::Cut(target, app.paths.iter().cloned().collect()));
                }
            }
        }

        ops
    }

    pub fn check_inactive_apps(&mut self) -> Vec<(String, bool)> {
        let ops = self.plan_inactive_app_ops();
        let mut events = Vec::new();
        for op in ops {
            match op {
                AutoCutOp::Restore(target_app) => {
                    let (ok, _) = self.restore_app_network(&target_app);
                    if ok {
                        events.push((target_app, true));
                    }
                }
                AutoCutOp::Cut(target, paths) => {
                    let (ok, _) = block_program_network(&paths, &target);
                    self.apply_cut_result(&target, paths, true, ok);
                    if ok {
                        events.push((target, true));
                    }
                }
            }
        }
        events
    }

    pub fn snooze_process(&mut self, pid: u32, app_name: Option<&str>, duration_sec: u64) {
        let exp = Instant::now() + Duration::from_secs(duration_sec);
        self.snoozed_alerts.insert(pid.to_string(), exp);
        if let Some(name) = app_name {
            self.snoozed_alerts.insert(name.to_string(), exp);
        }
        self.active_alerts.remove(&pid);
    }

    pub fn get_stats(&self) -> NetworkStats {
        let total = self.today_sent + self.today_recv;
        NetworkStats {
            date: self.today_date.clone(),
            bytes_total: total,
            bytes_sent: self.today_sent,
            bytes_recv: self.today_recv,
            mb_total: (total as f64) / (1024.0 * 1024.0),
            mb_sent: (self.today_sent as f64) / (1024.0 * 1024.0),
            mb_recv: (self.today_recv as f64) / (1024.0 * 1024.0),
            speed_up: self.speed_up,
            speed_down: self.speed_down,
            speed_up_str: format_speed(self.speed_up),
            speed_down_str: format_speed(self.speed_down),
            active_adapter: self.active_adapter.clone(),
        }
    }

    pub fn get_top_apps(&self, limit: i32) -> Vec<AppUsageInfo> {
        let total_day = self.today_sent + self.today_recv;

        // Merge all applications: those with bandwidth today, active sockets, cut network, or blocked
        let mut all_apps: HashSet<String> = self.app_day_bytes.keys().cloned().collect();
        for name in self.app_active_pids.keys() {
            all_apps.insert(name.clone());
        }
        for name in &self.cut_network_apps {
            all_apps.insert(name.clone());
        }
        for name in &self.blocked_apps {
            all_apps.insert(name.clone());
        }

        let mut apps: Vec<String> = all_apps.into_iter().collect();

        apps.sort_by(|a, b| {
            let speed_a = self.app_live_speeds.get(a).copied().unwrap_or(0.0);
            let speed_b = self.app_live_speeds.get(b).copied().unwrap_or(0.0);
            let day_a = self.app_day_bytes.get(a).copied().unwrap_or(0);
            let day_b = self.app_day_bytes.get(b).copied().unwrap_or(0);

            let act_a = if speed_a > 1024.0 { 1 } else { 0 };
            let act_b = if speed_b > 1024.0 { 1 } else { 0 };

            act_b
                .cmp(&act_a)
                .then(
                    speed_b
                        .partial_cmp(&speed_a)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
                .then(day_b.cmp(&day_a))
                .then(a.cmp(b))
        });

        let total_count = apps.len();
        let selected = if limit <= 0 {
            apps
        } else {
            apps.into_iter().take(limit as usize).collect()
        };

        let mut results = Vec::new();
        for app in selected {
            let day_b = self.app_day_bytes.get(&app).copied().unwrap_or(0);
            let day_mb = (day_b as f64) / (1024.0 * 1024.0);
            let is_net_cut = self.is_app_network_cut(&app);
            let speed = if is_net_cut {
                0.0
            } else {
                self.app_live_speeds.get(&app).copied().unwrap_or(0.0)
            };
            let pct = if total_day > 0 && day_b > 0 {
                ((day_b as f64) / (total_day as f64) * 100.0).clamp(1.0, 100.0)
            } else {
                0.0
            };

            let pids: Vec<u32> = self
                .app_active_pids
                .get(&app)
                .map(|s| s.iter().copied().collect())
                .unwrap_or_default();
            let exes: Vec<String> = self
                .app_active_exes
                .get(&app)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default();
            let paths: Vec<String> = self
                .app_active_paths
                .get(&app)
                .map(|s| s.iter().cloned().collect())
                .unwrap_or_default();

            let is_crit = is_critical_process_name(&app)
                || exes.iter().any(|e| is_critical_process_name(e))
                || paths.iter().any(|p| is_critical_process_name(p));

            let day_str = if day_mb < 1024.0 {
                format!("{:.1} MB", day_mb)
            } else {
                format!("{:.2} GB", day_mb / 1024.0)
            };

            let is_auto_enabled = self.is_app_auto_cut_enabled(&app);
            let is_auto_cut = self
                .auto_cut_active_apps
                .iter()
                .any(|a| app_names_match(a, &app));
            let auto_status = if is_auto_cut {
                "Suspended (Auto)".to_string()
            } else if is_auto_enabled {
                if let Some((_, last_active)) = self
                    .app_last_active_time
                    .iter()
                    .find(|(k, _)| app_names_match(k, &app))
                {
                    let el = last_active.elapsed().as_secs();
                    if el == 0 {
                        "Focused".to_string()
                    } else {
                        format!("Idle {}s/{}s", el, self.config.auto_cut_inactive_sec)
                    }
                } else {
                    format!("Idle 0s/{}s", self.config.auto_cut_inactive_sec)
                }
            } else {
                String::new()
            };

            results.push(AppUsageInfo {
                name: app.clone(),
                day_mb,
                day_str,
                speed,
                speed_str: format_speed(speed),
                is_active: !is_net_cut && speed > 1024.0,
                percent: pct,
                pids,
                exes,
                paths,
                is_critical: is_crit,
                is_blocked: self.is_app_blocked(&app),
                is_net_cut,
                is_auto_cut,
                is_auto_cut_enabled: is_auto_enabled,
                auto_cut_status: auto_status,
                total_count,
            });
        }

        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_cut_plans_exact_paths_and_retries_failed_restores() {
        let dir = std::env::temp_dir().join(format!("bandpill-planner-{}", std::process::id()));
        let config = Config {
            auto_cut_enabled: true,
            auto_cut_inactive_apps: vec!["Code".into()],
            auto_cut_inactive_sec: 10,
            ..Default::default()
        };
        let mut tracker = NetworkTracker::with_data_dir(config, dir.clone());
        let path = r"C:\Editor\code.exe".to_string();
        tracker
            .running_app_names
            .insert(path.clone(), "VS Code".into());
        tracker
            .running_app_names
            .insert(r"C:\Other\encode.exe".into(), "Encode".into());
        let now = Instant::now();
        assert!(tracker.plan_for_foreground(Some("VS Code"), now).is_empty());
        let later = now + Duration::from_secs(11);
        assert_eq!(
            tracker.plan_for_foreground(None, later),
            [AutoCutOp::Cut("Code".into(), vec![path.clone()])]
        );
        tracker.apply_cut_result("Code", vec![path.clone()], true, true);
        for _ in 0..2 {
            assert_eq!(
                tracker.plan_for_foreground(Some("VS Code"), later),
                [AutoCutOp::Restore("Code".into())]
            );
            tracker.apply_restore_result("Code", false);
            assert!(tracker.auto_cut_active_apps.contains("Code"));
        }
        tracker.apply_restore_result("Code", true);
        assert!(tracker.cut_network_paths.is_empty());
        assert!(tracker.auto_cut_active_apps.is_empty());
        tracker.apply_cut_result("Code", vec![path], false, true);
        assert!(tracker
            .plan_for_foreground(Some("VS Code"), later)
            .is_empty());
        tracker.toggle_auto_cut_master(false);
        let saved = crate::config::load_config_from(&dir);
        assert!(!saved.auto_cut_enabled);
        assert_eq!(saved.cut_network_apps, ["Code"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
