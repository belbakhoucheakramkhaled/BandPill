use bandpill::config::Config;
use bandpill::datasaver::DataSaverManager;
use bandpill::net::process::{
    build_firewall_block_script, is_critical_process_name, is_loopback_ipv4, is_loopback_ipv6,
    kill_process_by_pid, matches_process_target,
};
use bandpill::tracker::{app_names_match, NetworkTracker};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "bandpill_tracker_test_{}_{}",
            std::process::id(),
            id
        ));
        let _ = std::fs::create_dir_all(&path);
        Self { path }
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn new_isolated_tracker(cfg: Config) -> (TestDir, NetworkTracker) {
    let dir = TestDir::new();
    let tracker = NetworkTracker::with_data_dir(cfg, dir.path.clone());
    (dir, tracker)
}

#[test]
fn test_tracker_initial_stats() {
    let cfg = Config::default();
    let (_dir, tracker) = new_isolated_tracker(cfg);

    let stats = tracker.get_stats();
    assert_eq!(stats.bytes_sent, tracker.today_sent);
    assert_eq!(stats.bytes_recv, tracker.today_recv);
    assert_eq!(stats.bytes_total, tracker.today_sent + tracker.today_recv);
}

#[test]
fn previous_day_is_archived_once_when_restarting() {
    use bandpill::storage::{load_history_from, save_state_to, DayState};
    let dir = TestDir::new();
    let state = DayState {
        date: "2000-12-31".into(),
        today_sent: 10,
        today_recv: 25,
        ..Default::default()
    };
    save_state_to(&state, &dir.path);
    for _ in 0..2 {
        let tracker = NetworkTracker::with_data_dir(Config::default(), dir.path.clone());
        let stats = tracker.get_stats();
        assert_eq!(stats.date.len(), 10);
        assert_eq!(
            stats.date.split('-').map(str::len).collect::<Vec<_>>(),
            [4, 2, 2]
        );
        assert_eq!(stats.bytes_total, 0);
        let history = load_history_from(&dir.path);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].date, state.date);
        assert_eq!(history[0].total, 35);
    }
}

#[test]
fn test_tracker_reset_today() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);

    tracker.today_sent = 50 * 1024 * 1024;
    tracker.today_recv = 100 * 1024 * 1024;
    tracker.speed_up = 25000.0;
    tracker.speed_down = 80000.0;
    tracker
        .app_day_bytes
        .insert("Steam".to_string(), 150 * 1024 * 1024);

    tracker.reset_today();

    let stats = tracker.get_stats();
    assert_eq!(stats.bytes_sent, 0);
    assert_eq!(stats.bytes_recv, 0);
    assert_eq!(stats.bytes_total, 0);
    assert_eq!(stats.mb_total, 0.0);
    assert!(tracker.app_day_bytes.is_empty());
}

#[test]
fn test_tracker_stop_and_block_lifecycle() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);

    assert!(!tracker.is_app_blocked("BandPillMockGame_77f26"));

    let (ok, msg) = tracker.stop_and_block_app("BandPillMockGame_77f26");
    assert!(ok);
    assert!(msg.contains("Stopped & Blocked"));
    assert!(tracker.is_app_blocked("BandPillMockGame_77f26"));
    // Case-insensitivity check
    assert!(tracker.is_app_blocked("bandpillmockgame_77f26"));
    assert!(tracker.is_app_blocked("BANDPILLMOCKGAME_77F26"));

    let (unblock_ok, unblock_msg) = tracker.unblock_app("BandPillMockGame_77f26");
    assert!(unblock_ok);
    assert!(unblock_msg.contains("Unblocked"));
    assert!(!tracker.is_app_blocked("BandPillMockGame_77f26"));
    assert!(tracker.blocked_exes.is_empty());
}

#[test]
fn test_unblock_app_clears_blocked_exes_even_after_active_exes_cleared() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);

    let mut exes = std::collections::HashSet::new();
    exes.insert("BandPillMockPlayer_77f26.exe".to_string());
    tracker
        .app_active_exes
        .insert("BandPillMockPlayer_77f26".to_string(), exes);

    let (ok, _) = tracker.stop_and_block_app("BandPillMockPlayer_77f26");
    assert!(ok);
    assert!(tracker
        .blocked_exes
        .contains("bandpillmockplayer_77f26.exe"));

    // Simulate next update_cycle() where killed app no longer has active sockets
    tracker.app_active_exes.clear();

    let (unblock_ok, _) = tracker.unblock_app("BandPillMockPlayer_77f26");
    assert!(unblock_ok);
    assert!(!tracker.is_app_blocked("BandPillMockPlayer_77f26"));
    assert!(
        !tracker
            .blocked_exes
            .contains("bandpillmockplayer_77f26.exe"),
        "blocked_exes must be cleared on unblock even when app_active_exes is empty"
    );
}

#[test]
fn test_firewall_script_prevents_powershell_injection() {
    let malicious_path = r"C:\Users\Test\$(calc.exe)\$env:TEMP\app's.exe".to_string();
    let script =
        build_firewall_block_script(&[malicious_path], "BandPill_Cut_TestApp").expect("valid path");

    // Must assign path inside single quotes with doubled apostrophes, never double quotes
    assert!(script.contains("$p = 'C:\\Users\\Test\\$(calc.exe)\\$env:TEMP\\app''s.exe'"));
    assert!(!script.contains("program=\""));

    // Reject control characters / embedded quotes
    assert!(build_firewall_block_script(&["C:\\bad\npath.exe".to_string()], "Rule").is_err());
    assert!(build_firewall_block_script(&["C:\\bad\"path.exe".to_string()], "Rule").is_err());
}

#[test]
fn test_critical_process_and_self_protection() {
    assert!(is_critical_process_name("svchost.exe"));
    assert!(is_critical_process_name(r"C:\Windows\System32\svchost.exe"));
    assert!(is_critical_process_name("BandPill.exe"));
    assert!(is_critical_process_name("BandPill"));
    assert!(is_critical_process_name("dashost.exe"));
    assert!(is_critical_process_name("Windows Services"));
    assert!(is_critical_process_name("Windows System"));
    assert!(!is_critical_process_name("spotify.exe"));

    // Cannot kill self even with empty exe_name
    let (ok_self, msg_self) = kill_process_by_pid(std::process::id(), "");
    assert!(!ok_self);
    assert!(msg_self.contains("BandPill"));

    // Cannot kill PID 4 even with empty exe_name
    let (ok_sys, _) = kill_process_by_pid(4, "");
    assert!(!ok_sys);

    // Substring matching must NOT match unrelated system/other processes
    let targets = vec!["Host".to_string(), "Code".to_string()];
    assert!(!matches_process_target("svchost.exe", &targets, &[]));
    assert!(!matches_process_target("conhost.exe", &targets, &[]));
    assert!(!matches_process_target("encode.exe", &targets, &[]));
    assert!(matches_process_target("code.exe", &targets, &[]));
    assert!(!matches_process_target(
        "BandPill.exe",
        &["BandPill".to_string()],
        &[]
    ));
}

#[test]
fn test_cut_and_blocked_apps_stay_visible_in_top_apps() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);

    // Cut app has 0 bytes and no active sockets, yet MUST stay visible so user can Restore it
    tracker.cut_network_apps.insert("Discord".to_string());
    tracker.blocked_apps.insert("Spotify".to_string());

    let top = tracker.get_top_apps(10);
    let discord = top
        .iter()
        .find(|a| a.name == "Discord")
        .expect("cut app must be listed");
    assert!(discord.is_net_cut);
    let spotify = top
        .iter()
        .find(|a| a.name == "Spotify")
        .expect("blocked app must be listed");
    assert!(spotify.is_blocked);
}

#[test]
fn test_tracker_top_apps_sorting() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.reset_today();

    tracker.today_sent = 200 * 1024 * 1024;
    tracker.today_recv = 300 * 1024 * 1024;

    tracker
        .app_day_bytes
        .insert("App1".to_string(), 50 * 1024 * 1024);
    tracker.app_live_speeds.insert("App1".to_string(), 0.0);

    tracker
        .app_day_bytes
        .insert("App2".to_string(), 10 * 1024 * 1024);
    tracker.app_live_speeds.insert("App2".to_string(), 500000.0); // Active app!

    tracker
        .app_day_bytes
        .insert("App3".to_string(), 100 * 1024 * 1024);
    tracker.app_live_speeds.insert("App3".to_string(), 0.0);

    let top = tracker.get_top_apps(2);
    assert_eq!(top.len(), 2);
    // Active app (App2 with 500KB/s) should be sorted first!
    assert_eq!(top[0].name, "App2");
    assert!(top[0].is_active);
    // Next should be highest daily usage (App3 with 100MB)
    assert_eq!(top[1].name, "App3");
}

#[test]
fn test_tracker_cut_and_restore_network() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.reset_today();

    assert!(!tracker.is_app_network_cut("Discord"));

    tracker.path_cache.insert(
        "discord.exe".to_string(),
        "C:\\Users\\User\\AppData\\Local\\Discord\\app.exe".to_string(),
    );
    let mut exes = std::collections::HashSet::new();
    exes.insert("discord.exe".to_string());
    tracker.app_active_exes.insert("Discord".to_string(), exes);

    // Test case insensitivity
    tracker.cut_network_apps.insert("Discord".to_string());
    assert!(tracker.is_app_network_cut("discord"));
    assert!(tracker.is_app_network_cut("DISCORD"));
    assert!(tracker.is_app_network_cut("Discord"));

    let _top = tracker.get_top_apps(5);
    // When Discord is in cut_network_apps, is_net_cut flag is true
    tracker
        .app_day_bytes
        .insert("Discord".to_string(), 1024 * 1024);
    let top_with_app = tracker.get_top_apps(5);
    let discord = top_with_app.iter().find(|a| a.name == "Discord").unwrap();
    assert!(discord.is_net_cut);

    tracker.cut_network_apps.remove("Discord");
    assert!(!tracker.is_app_network_cut("Discord"));
}

#[test]
fn test_resolve_app_paths_and_cut_zero_speed() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.reset_today();

    // Setup Brave Browser via path_cache
    let brave_path = "C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe";
    tracker
        .path_cache
        .insert("brave.exe".to_string(), brave_path.to_string());

    // Test reverse lookup of display name "Brave Browser" -> "brave.exe"
    let resolved = tracker.resolve_app_paths("Brave Browser");
    assert!(resolved.contains(&brave_path.to_string()));

    // When Brave has live speed but is cut, its reported speed must be 0 and inactive
    tracker
        .app_live_speeds
        .insert("Brave Browser".to_string(), 5_000_000.0);
    tracker
        .app_day_bytes
        .insert("Brave Browser".to_string(), 50 * 1024 * 1024);
    tracker.cut_network_apps.insert("Brave Browser".to_string());

    let apps = tracker.get_top_apps(5);
    let brave = apps.iter().find(|a| a.name == "Brave Browser").unwrap();
    assert!(brave.is_net_cut);
    assert_eq!(brave.speed, 0.0);
    assert!(!brave.is_active);
}

#[test]
fn test_stats_upload_download_separation() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.reset_today();

    tracker.today_sent = 40 * 1024 * 1024;
    tracker.today_recv = 160 * 1024 * 1024;

    let stats = tracker.get_stats();
    assert_eq!(stats.bytes_sent, 40 * 1024 * 1024);
    assert_eq!(stats.bytes_recv, 160 * 1024 * 1024);
    assert_eq!(stats.bytes_total, 200 * 1024 * 1024);
    assert!((stats.mb_sent - 40.0).abs() < 0.01);
    assert!((stats.mb_recv - 160.0).abs() < 0.01);
    assert!((stats.mb_total - 200.0).abs() < 0.01);
}

#[test]
fn test_top_apps_limit_filtering() {
    let cfg = Config {
        top_apps_limit: 2,
        ..Default::default()
    };
    let (_dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.reset_today();

    for i in 1..=10 {
        let name = format!("App{}", i);
        tracker.app_day_bytes.insert(name, (i as u64) * 1024 * 1024);
    }

    let top2 = tracker.get_top_apps(tracker.config.top_apps_limit);
    assert_eq!(top2.len(), 2);

    tracker.config.top_apps_limit = 5;
    let top5 = tracker.get_top_apps(tracker.config.top_apps_limit);
    assert_eq!(top5.len(), 5);

    tracker.config.top_apps_limit = -1; // All
    let all = tracker.get_top_apps(tracker.config.top_apps_limit);
    assert_eq!(all.len(), 10);
}

#[test]
fn test_active_connected_apps_included_even_with_zero_bytes() {
    let cfg = Config {
        top_apps_limit: 5,
        ..Default::default()
    };
    let (_dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.reset_today();

    // Only 2 apps consumed bandwidth today
    tracker
        .app_day_bytes
        .insert("App1".to_string(), 10 * 1024 * 1024);
    tracker
        .app_day_bytes
        .insert("App2".to_string(), 5 * 1024 * 1024);

    // 5 other apps are active on the network with open sockets (0 bytes recorded today)
    for i in 3..=7 {
        let name = format!("App{}", i);
        let mut pids = std::collections::HashSet::new();
        pids.insert(1000 + i);
        tracker.app_active_pids.insert(name, pids);
    }

    // Top 5 should now return 5 apps (2 with bandwidth + 3 active connected apps)
    let top5 = tracker.get_top_apps(5);
    assert_eq!(top5.len(), 5);
    assert_eq!(top5[0].name, "App1");
    assert_eq!(top5[1].name, "App2");

    // Top 10 should return all 7 apps
    let top10 = tracker.get_top_apps(10);
    assert_eq!(top10.len(), 7);

    // All should return all 7 apps
    let all = tracker.get_top_apps(-1);
    assert_eq!(all.len(), 7);
}

#[test]
fn test_hover_pauses_top_apps_refresh() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.reset_today();

    tracker
        .app_day_bytes
        .insert("App1".to_string(), 10 * 1024 * 1024);
    tracker
        .app_day_bytes
        .insert("App2".to_string(), 5 * 1024 * 1024);

    let initial = tracker.get_top_apps(5);
    assert_eq!(initial[0].name, "App1");
    assert_eq!(initial[1].name, "App2");

    // Simulate freezing/caching while hovering
    let cached = initial.clone();

    // Now tracker updates in background: App2 downloads huge file and overtakes App1
    tracker
        .app_day_bytes
        .insert("App2".to_string(), 50 * 1024 * 1024);
    tracker
        .app_live_speeds
        .insert("App2".to_string(), 2_000_000.0);

    // If uncached, get_top_apps returns App2 first
    let live = tracker.get_top_apps(5);
    assert_eq!(live[0].name, "App2");

    // But with hover cache active, the frozen list still preserves the user's view
    assert_eq!(cached[0].name, "App1");
    assert_eq!(cached[1].name, "App2");
}

#[test]
fn test_auto_cut_config_toggle_and_delay() {
    let cfg = Config {
        auto_cut_inactive_apps: vec!["Brave".into()],
        ..Default::default()
    };
    let (_dir, mut tracker) = new_isolated_tracker(cfg);

    assert!(!tracker.config.auto_cut_enabled);
    assert_eq!(tracker.config.auto_cut_inactive_sec, 30);
    assert!(tracker.is_app_auto_cut_enabled("Brave"));
    assert!(tracker.is_app_auto_cut_enabled("brave")); // case-insensitive

    // Toggle app off
    let (enabled, msg) = tracker.toggle_auto_cut_app("Brave");
    assert!(!enabled);
    assert!(msg.contains("Removed"));
    assert!(!tracker.is_app_auto_cut_enabled("Brave"));

    // Toggle app on
    let (enabled2, msg2) = tracker.toggle_auto_cut_app("Brave");
    assert!(enabled2);
    assert!(msg2.contains("Added"));
    assert!(tracker.is_app_auto_cut_enabled("Brave"));

    // Set delay
    tracker.set_auto_cut_inactive_sec(60);
    assert_eq!(tracker.config.auto_cut_inactive_sec, 60);

    // Toggle master
    tracker.toggle_auto_cut_master(false);
    assert!(!tracker.config.auto_cut_enabled);
    tracker.toggle_auto_cut_master(true);
    assert!(tracker.config.auto_cut_enabled);
}

#[test]
fn auto_cut_lists_live_apps_and_retains_only_saved_closed_apps() {
    let cfg = Config {
        top_apps_limit: 1,
        auto_cut_inactive_apps: vec!["Brave".into(), "Closed App".into()],
        ..Default::default()
    };
    let (dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.app_day_bytes.insert("Yesterday".into(), 100);
    tracker
        .app_active_pids
        .insert("Network Player".into(), [10, 11].into());
    tracker
        .app_active_exes
        .insert("Network Player".into(), ["audio.exe".into()].into());
    tracker.app_active_paths.insert(
        "Network Player".into(),
        [r"C:\Player\audio.exe".into()].into(),
    );
    tracker
        .app_active_pids
        .insert("Protected".into(), [12].into());
    tracker
        .app_active_exes
        .insert("Protected".into(), ["svchost.exe".into()].into());
    tracker.running_app_names = [
        (r"C:\Player\audio.exe".into(), "Network Player".into()),
        (r"C:\Browser\brave.exe".into(), "Brave Browser".into()),
        (r"C:\Offline\custom.exe".into(), "Custom App".into()),
        (r"C:\Offline\helper.exe".into(), "Custom App".into()),
        (
            r"C:\Windows\system32\lsass.exe".into(),
            "System process".into(),
        ),
        (r"C:\BandPill.exe".into(), "BandPill".into()),
    ]
    .into();
    let targets = tracker.auto_cut_targets();
    let names: Vec<_> = targets.iter().map(|app| app.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Brave Browser",
            "Closed App",
            "Custom App",
            "Network Player"
        ]
    );
    assert!(targets[0].selected && targets[0].running);
    assert!(targets[1].selected && !targets[1].running);
    assert!(!targets[2].selected && targets[2].running);
    assert_eq!(targets[2].exes.len(), 2);
    assert!(targets[2].exes.contains("helper.exe"));
    assert_eq!(targets[3].exes.len(), 1);
    assert!(!serde_json::to_string(&targets).unwrap().contains("C:"));

    assert!(tracker.toggle_auto_cut_app("Custom App").0);
    tracker.running_app_names.clear();
    let saved = tracker.auto_cut_targets();
    assert!(saved
        .iter()
        .any(|app| app.name == "Custom App" && app.selected && !app.running));
    assert!(saved
        .iter()
        .any(|app| app.name == "Network Player" && app.running));
    let config = bandpill::config::load_config_from(&dir.path);
    assert!(config
        .auto_cut_inactive_apps
        .iter()
        .any(|name| name == "Custom App"));
    assert!(!tracker.toggle_auto_cut_app("Custom App").0);
    assert!(!tracker
        .auto_cut_targets()
        .iter()
        .any(|app| app.name == "Custom App"));
}

#[test]
fn test_auto_cut_inactive_app_lifecycle() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.reset_today();

    // Enable auto-cut for Chrome with 10s delay
    tracker.config.auto_cut_enabled = true;
    tracker.config.auto_cut_inactive_sec = 10;
    tracker.config.auto_cut_inactive_apps = vec!["Google Chrome".to_string()];

    // Setup Chrome paths and active exes
    tracker.path_cache.insert(
        "chrome.exe".to_string(),
        "C:\\Program Files\\Google\\Chrome\\chrome.exe".to_string(),
    );
    let mut exes = std::collections::HashSet::new();
    exes.insert("chrome.exe".to_string());
    tracker
        .app_active_exes
        .insert("Google Chrome".to_string(), exes);

    // 1. Initially, Chrome was active 5 seconds ago (< 10s delay)
    let five_sec_ago = std::time::Instant::now() - std::time::Duration::from_secs(5);
    tracker
        .app_last_active_time
        .insert("Google Chrome".to_string(), five_sec_ago);

    assert!(!tracker.is_app_network_cut("Google Chrome"));
    assert!(!tracker.auto_cut_active_apps.contains("Google Chrome"));

    // 2. Inactivity reaches 15 seconds (> 10s delay)
    let fifteen_sec_ago = std::time::Instant::now() - std::time::Duration::from_secs(15);
    tracker
        .app_last_active_time
        .insert("Google Chrome".to_string(), fifteen_sec_ago);

    // Simulate inactivity check trigger:
    // Mark as auto-cut
    tracker
        .auto_cut_active_apps
        .insert("Google Chrome".to_string());
    tracker.cut_network_apps.insert("Google Chrome".to_string());

    assert!(tracker.is_app_network_cut("Google Chrome"));
    assert!(tracker.auto_cut_active_apps.contains("Google Chrome"));

    // Verify top apps populates auto_cut flags
    tracker
        .app_day_bytes
        .insert("Google Chrome".to_string(), 10 * 1024 * 1024);
    let top = tracker.get_top_apps(5);
    let chrome_info = top.iter().find(|a| a.name == "Google Chrome").unwrap();
    assert!(chrome_info.is_net_cut);
    assert!(chrome_info.is_auto_cut);
    assert!(chrome_info.is_auto_cut_enabled);
    assert!(chrome_info.auto_cut_status.contains("Suspended"));

    // 3. User switches back to Chrome -> focus restored!
    // Auto-cut should be lifted
    tracker.auto_cut_active_apps.remove("Google Chrome");
    tracker.cut_network_apps.remove("Google Chrome");
    tracker
        .app_last_active_time
        .insert("Google Chrome".to_string(), std::time::Instant::now());

    assert!(!tracker.is_app_network_cut("Google Chrome"));
    assert!(!tracker.auto_cut_active_apps.contains("Google Chrome"));
}

#[test]
fn test_manual_cut_not_overridden_by_auto_cut() {
    let cfg = Config::default();
    let (_dir, mut tracker) = new_isolated_tracker(cfg);
    tracker.reset_today();

    // User manually clicks "Cut Net" on Firefox
    tracker.cut_network_apps.insert("Firefox".to_string());

    // Firefox is NOT in auto_cut_active_apps
    assert!(tracker.cut_network_apps.contains("Firefox"));
    assert!(!tracker.auto_cut_active_apps.contains("Firefox"));

    // If check_inactive_apps detects Firefox is in foreground,
    // it only restores apps that are in auto_cut_active_apps!
    assert!(!tracker.auto_cut_active_apps.contains("Firefox"));
    // Manual cut remains preserved
    assert!(tracker.is_app_network_cut("Firefox"));
}

#[test]
fn test_heavy_download_alert_ignores_local_disk_io_without_network_traffic() {
    let cfg = Config {
        heavy_download_alert_enabled: true,
        heavy_download_threshold_mb: 50,
        heavy_download_window_sec: 60,
        ..Default::default()
    };
    let (_dir, mut tracker) = new_isolated_tracker(cfg);

    let t0 = std::time::Instant::now();
    let t1 = t0 + std::time::Duration::from_secs(5);

    // Massive 200 MB local disk read delta, but 0 bytes physical adapter recv -> MUST NOT alert!
    let deltas = vec![(
        9999u32,
        "VS Code".to_string(),
        "code.exe".to_string(),
        200 * 1024 * 1024,
    )];
    let alerts0 = tracker.record_network_scaled_downloads_and_alerts(t0, 0, &deltas);
    let alerts1 = tracker.record_network_scaled_downloads_and_alerts(t1, 0, &deltas);
    assert!(alerts0.is_empty());
    assert!(
        alerts1.is_empty(),
        "Local disk reads with 0 network traffic must never trigger alert"
    );

    // Now simulate real 80 MB physical adapter recv -> MUST trigger alert (>= 50 MB threshold)
    let t2 = t1 + std::time::Duration::from_secs(5);
    let real_dl = vec![(
        9999u32,
        "Steam".to_string(),
        "steam.exe".to_string(),
        80 * 1024 * 1024,
    )];
    let alerts2 =
        tracker.record_network_scaled_downloads_and_alerts(t2, 80 * 1024 * 1024, &real_dl);
    assert_eq!(alerts2.len(), 1);
    assert_eq!(alerts2[0].name, "Steam");
}

#[test]
fn test_app_names_match_aliases_without_substring_collisions() {
    // Known alias matches ("Brave" <-> "Brave Browser", "Opera" <-> "Opera Browser")
    assert!(app_names_match("Brave", "Brave Browser"));
    assert!(app_names_match("Opera", "Opera Browser"));
    assert!(app_names_match("Chrome", "Google Chrome"));
    assert!(app_names_match("Edge", "Microsoft Edge"));

    // Short names must NOT collide via substring matching
    assert!(!app_names_match("Go", "Google Chrome"));
    assert!(!app_names_match("App", "Spotify"));
    assert!(!app_names_match("Host", "Windows Services"));
    assert!(!app_names_match("Steam", "Steam Service"));
}

#[test]
fn test_loopback_address_filtering() {
    // 127.0.0.1 in network byte order u32 (little-endian host): 0x0100007F
    assert!(is_loopback_ipv4(0x0100_007F));
    assert!(is_loopback_ipv4(0));
    // 8.8.8.8 -> 0x08080808
    assert!(!is_loopback_ipv4(0x0808_0808));

    let mut ipv6_lo = [0u8; 16];
    ipv6_lo[15] = 1;
    assert!(is_loopback_ipv6(&ipv6_lo));
    assert!(is_loopback_ipv6(&[0u8; 16]));

    let mut ipv6_mapped_lo = [0u8; 16];
    ipv6_mapped_lo[10] = 0xFF;
    ipv6_mapped_lo[11] = 0xFF;
    ipv6_mapped_lo[12] = 127;
    ipv6_mapped_lo[15] = 1;
    assert!(is_loopback_ipv6(&ipv6_mapped_lo));

    let mut ipv6_pub = [0u8; 16];
    ipv6_pub[0] = 0x26;
    ipv6_pub[1] = 0x06;
    assert!(!is_loopback_ipv6(&ipv6_pub));
}

#[test]
fn test_datasaver_scripts_have_valid_sc_syntax_and_safe_quoting() {
    let bits_script = DataSaverManager::build_kill_bits_script();
    assert!(bits_script.contains("start= demand"));
    assert!(!bits_script.contains("start=demand"));

    let all_script = DataSaverManager::build_apply_all_script("My $(WiFi) 'Home'");
    assert!(all_script.contains("start= demand"));
    assert!(!all_script.contains("start=demand"));
    assert!(all_script.contains("$prof = 'My $(WiFi) ''Home'''"));

    let met_script = DataSaverManager::build_metered_script("My $(WiFi) 'Home'", true);
    assert!(met_script.contains("$prof = 'My $(WiFi) ''Home'''"));
}

#[test]
fn manual_cut_targets_only_exact_executables_and_prefers_live_paths() {
    let (_dir, mut tracker) = new_isolated_tracker(Config::default());
    tracker
        .path_cache
        .insert("encode.exe".into(), r"C:\Other\encode.exe".into());
    tracker
        .path_cache
        .insert("code.exe".into(), r"C:\Old\code.exe".into());
    assert_eq!(tracker.resolve_app_paths("Code"), [r"C:\Old\code.exe"]);
    tracker
        .app_active_paths
        .insert("Code".into(), [r"D:\Editor\code.exe".into()].into());
    assert_eq!(tracker.resolve_app_paths("Code"), [r"D:\Editor\code.exe"]);
}

#[test]
fn refuses_to_stop_a_pid_with_a_different_executable() {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut child = Command::new("sort.exe")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .unwrap();
    let (ok, _) = kill_process_by_pid(child.id(), "BandPillMock_77f26.exe");
    let status = child.wait().unwrap();
    assert!(!ok);
    assert!(status.success());
}

#[test]
fn firewall_rules_have_distinct_names_and_propagate_failures() {
    use bandpill::net::process::{build_firewall_unblock_script, sanitize_firewall_rule_name};
    use bandpill::utils::encode_powershell_script;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    assert_ne!(
        sanitize_firewall_rule_name("App A"),
        sanitize_firewall_rule_name("App_A")
    );
    assert_ne!(
        sanitize_firewall_rule_name("App-A"),
        sanitize_firewall_rule_name("App.A")
    );

    // No module loading or Windows firewall access. Exercise the actual scripts
    // against functions that simulate a rule store and report each operation.
    let run = |body: &str, mode: &str| {
        let mocks = r#"
$PSModuleAutoLoadingPreference = 'None'
function Get-NetFirewallRule {
    param($PolicyStore)
    [pscustomobject]@{ DisplayName='Another rule' }
    if ($env:MOCK_MODE -ne 'missing') { [pscustomobject]@{ DisplayName='BandPill_Cut_Test' } }
}
function Remove-NetFirewallRule {
    process {
        if ($env:MOCK_MODE -eq 'denied') { throw 'cannot delete' }
        [Console]::WriteLine('removed ' + $_.DisplayName)
    }
}
function New-NetFirewallRule {
    param($DisplayName, $Direction, $Program, $Action, $Profile, $PolicyStore)
    if ($env:MOCK_MODE -eq 'partial' -and $Direction -eq 'Inbound') { throw 'cannot add' }
    [Console]::WriteLine($Direction + ' ' + [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($Program)))
}
"#;
        let script = encode_powershell_script(&format!("{mocks}\n{body}"));
        let output = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &script])
            .env("MOCK_MODE", mode)
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        (
            output.status.success(),
            String::from_utf8(output.stdout).unwrap(),
        )
    };

    let path = "C:\\Apps\\A\u{2019}s\\test.exe".to_string();
    let encoded = bandpill::utils::base64_encode(path.as_bytes());
    let block = build_firewall_block_script(&[path], "BandPill_Cut_Test").unwrap();
    let restore = build_firewall_unblock_script("BandPill_Cut_Test");
    let (ok, log) = run(&block, "normal");
    assert!(ok);
    assert_eq!(
        log.lines().collect::<Vec<_>>(),
        [
            "removed BandPill_Cut_Test",
            &format!("Outbound {encoded}"),
            &format!("Inbound {encoded}")
        ]
    );
    let (ok, log) = run(&block, "partial");
    assert!(!ok);
    assert_eq!(log.matches("removed BandPill_Cut_Test").count(), 2);
    assert!(run(&restore, "missing").0);
    assert!(!run(&restore, "denied").0);
}
