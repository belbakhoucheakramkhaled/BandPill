use std::cell::Cell;
use std::collections::{HashSet, VecDeque};
use std::num::NonZeroIsize;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, GetSystemMetrics, IsIconic, PostMessageW,
    SetForegroundWindow, SetWindowPos, ShowWindow, SystemParametersInfoW, SM_CXSCREEN, SM_CYSCREEN,
    SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_RESTORE, SW_SHOW,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOW_EX_STYLE, WM_APP, WS_OVERLAPPEDWINDOW,
};
use wry::{
    raw_window_handle::{RawWindowHandle, Win32WindowHandle, WindowHandle},
    NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
};

use crate::config::get_config_dir;
use crate::datasaver::DataSaverManager;
use crate::tracker::{NetworkStats, NetworkTracker};
use crate::ui::app_icons::get_cached_exe_icon;
use crate::ui::theme::{apply_window_titlebar_styling, is_system_dark_theme};
use crate::utils::{
    base64_encode, format_usage, get_system_dpi_scale, get_window_dpi_scale, is_admin, scale_px,
    to_wide_chars, unscale_px,
};

pub const WM_DASHBOARD_ACTION: u32 = WM_APP + 1;
pub const WM_DASHBOARD_REFRESH: u32 = WM_APP + 2;

pub const FLYOUT_CLASS_NAME: &str = "BandPillFlyoutClass";

pub const DEFAULT_WINDOW_WIDTH: i32 = 1020;
pub const DEFAULT_WINDOW_HEIGHT: i32 = 690;
pub const MIN_WINDOW_WIDTH: i32 = 660;
pub const MIN_WINDOW_HEIGHT: i32 = 480;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FlyoutTab {
    Overview,
    DataSaver,
    Settings,
    About,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(
    tag = "action",
    content = "value",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub enum FlyoutAction {
    Ready,
    Close,
    SwitchTab(FlyoutTab),
    SetTopAppsLimit(i32),
    CutAppNetwork(String),
    RestoreAppNetwork(String),
    ToggleAutoCutApp(String),
    SetAutoCutInactiveSec(u64),
    ToggleAutoCutMaster(bool),
    KillApp(String),
    StopAndBlockApp(String),
    UnblockApp(String),
    UnblockAll,
    KillProcess(u32),
    SnoozeAlert(u32),
    ToggleAlertEnabled,
    SetAlertThreshold(u64),
    SetUnitMode(String),
    SetTrackMode(String),
    TogglePill(bool),
    ToggleAutostart(bool),
    ResetToday,
    RestartAsAdmin,
    ExitApp,
    // Data Saver Actions
    ApplyAllProtections,
    StopDeliveryOptimization,
    OpenDeliveryOptimizationSettings,
    ToggleMetered,
    OpenNetworkSettings,
    KillBits,
    OpenServicesMsc,
}

impl FlyoutAction {
    // Only expose controls and process targets available in this instance.
    pub fn allowed(&self, tracker: &NetworkTracker) -> bool {
        match self {
            Self::SetUnitMode(mode) => matches!(mode.as_str(), "MB" | "MB_COMPACT" | "AUTO"),
            Self::SetTrackMode(mode) => matches!(mode.as_str(), "physical" | "all"),
            Self::SetTopAppsLimit(n) => matches!(n, -1 | 5 | 10),
            Self::SetAlertThreshold(mb) => matches!(mb, 50 | 100 | 250 | 500),
            Self::SetAutoCutInactiveSec(sec) => matches!(sec, 10 | 20 | 30 | 60 | 120 | 300),
            Self::ToggleAutoCutApp(name) => tracker
                .auto_cut_targets()
                .iter()
                .any(|app| app.name == *name),
            Self::KillProcess(pid) => tracker
                .active_alerts
                .get(pid)
                .is_some_and(|a| !a.is_critical),
            Self::SnoozeAlert(pid) => tracker.active_alerts.contains_key(pid),
            Self::CutAppNetwork(name) | Self::KillApp(name) | Self::StopAndBlockApp(name) => {
                tracker
                    .get_top_apps(-1)
                    .iter()
                    .any(|app| app.name == *name && !app.is_critical && !app.is_blocked)
            }
            Self::RestoreAppNetwork(name) => tracker.is_app_network_cut(name),
            Self::UnblockApp(name) => tracker.is_app_blocked(name),
            _ => true,
        }
    }
}

pub struct FluentFlyout {
    pub hwnd: HWND,
    pub is_open: bool,
    pub active_tab: FlyoutTab,
    view: WebView,
    actions: Receiver<FlyoutAction>,
    pending_refresh: Cell<bool>,
    ready: bool,
    feedback: Option<String>,
    sent_icons: HashSet<String>,
    samples: VecDeque<(Instant, f64, f64)>,
}

impl FluentFlyout {
    fn work_area() -> RECT {
        let mut work = RECT::default();
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETWORKAREA,
                0,
                Some(&mut work as *mut RECT as *mut std::ffi::c_void),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
            .is_ok()
        };
        if ok && work.right > work.left && work.bottom > work.top {
            work
        } else {
            RECT {
                left: 0,
                top: 0,
                right: unsafe { GetSystemMetrics(SM_CXSCREEN) },
                bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) } - 48,
            }
        }
    }

    pub fn new(
        h_instance: windows::Win32::Foundation::HINSTANCE,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Self::with_profile(h_instance, get_config_dir().join("WebView2"))
    }

    fn with_profile(
        h_instance: windows::Win32::Foundation::HINSTANCE,
        profile: std::path::PathBuf,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let initial_scale = get_system_dpi_scale();
        let work = Self::work_area();
        let work_logical_w = unscale_px((work.right - work.left).max(760), initial_scale);
        let work_logical_h = unscale_px((work.bottom - work.top).max(560), initial_scale);

        let client_w = DEFAULT_WINDOW_WIDTH
            .min(((work_logical_w as f32) * 0.90) as i32)
            .max(MIN_WINDOW_WIDTH.min(work_logical_w));
        let client_h = DEFAULT_WINDOW_HEIGHT
            .min(((work_logical_h as f32) * 0.84) as i32)
            .max(MIN_WINDOW_HEIGHT.min(work_logical_h));

        let mut outer = RECT {
            left: 0,
            top: 0,
            right: scale_px(client_w, initial_scale),
            bottom: scale_px(client_h, initial_scale),
        };
        unsafe {
            let _ = AdjustWindowRectEx(&mut outer, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0));
        }
        let outer_w = outer.right - outer.left;
        let outer_h = outer.bottom - outer.top;

        let x = work.left + ((work.right - work.left - outer_w) / 2).max(0);
        let y = work.top + ((work.bottom - work.top - outer_h) / 2).max(0);

        let wide_class = to_wide_chars(FLYOUT_CLASS_NAME);
        let wide_title = to_wide_chars("BandPill");

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(wide_class.as_ptr()),
                PCWSTR(wide_title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                x,
                y,
                outer_w,
                outer_h,
                None,
                None,
                h_instance,
                None,
            )?
        };

        let dark = is_system_dark_theme();
        apply_window_titlebar_styling(hwnd, dark);
        let html = include_str!("../../ui/index.html")
            .replace("/*STYLES*/", include_str!("../../ui/style.css"))
            .replace("/*APP*/", include_str!("../../ui/app.js"));
        let mut context = WebContext::new(Some(profile));
        let (sender, actions) = channel();
        let raw = NonZeroIsize::new(hwnd.0 as isize).ok_or("Missing dashboard window")?;
        // This UI thread owns the parent HWND until after the WebView is dropped.
        let parent = unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(raw)))
        };
        let loaded = Cell::new(false);
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_html(html)
            .with_incognito(true)
            .with_theme(wry::Theme::Auto)
            .with_background_color(if dark {
                (32, 32, 32, 255)
            } else {
                (243, 243, 243, 255)
            })
            .with_devtools(false)
            .with_default_context_menus(false)
            .with_browser_accelerator_keys(false)
            .with_navigation_handler(move |url| {
                (url == "about:blank" || url.starts_with("data:text/html")) && !loaded.replace(true)
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_drag_drop_handler(|_| true)
            .with_ipc_handler(move |request| {
                // Defer native operations until WebView2 has returned from its callback.
                if let Ok(action) = serde_json::from_str(request.body()) {
                    if sender.send(action).is_ok() {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(raw.get() as _),
                                WM_DASHBOARD_ACTION,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
            })
            .build(&parent)?;
        Ok(Self {
            hwnd,
            view,
            actions,
            is_open: false,
            active_tab: FlyoutTab::Overview,
            pending_refresh: Cell::new(false),
            ready: false,
            feedback: None,
            sent_icons: HashSet::new(),
            samples: VecDeque::with_capacity(61),
        })
    }

    pub fn refresh_theme(&self) {
        apply_window_titlebar_styling(self.hwnd, is_system_dark_theme());
    }

    pub fn update_dpi(&self, suggested_rect: Option<RECT>) {
        if let Some(r) = suggested_rect {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    pub fn min_track_size_phys(&self) -> (i32, i32) {
        let scale = get_window_dpi_scale(self.hwnd);
        (
            scale_px(MIN_WINDOW_WIDTH, scale),
            scale_px(MIN_WINDOW_HEIGHT, scale),
        )
    }

    pub fn show(&mut self, tab: Option<FlyoutTab>) {
        if let Some(t) = tab {
            self.active_tab = t;
        }
        self.is_open = true;
        let _ = self.view.set_visible(true);

        if !self.hwnd.is_invalid() {
            apply_window_titlebar_styling(self.hwnd, is_system_dark_theme());
            unsafe {
                if IsIconic(self.hwnd).as_bool() {
                    let _ = ShowWindow(self.hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(self.hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(self.hwnd);
                self.repaint();
            }
        }
    }

    pub fn close(&mut self) {
        self.is_open = false;
        let _ = self.view.evaluate_script("window.dismissOverlays?.()");
        let _ = self.view.set_visible(false);
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }

    pub fn toggle(&mut self) {
        let iconic = !self.hwnd.is_invalid() && unsafe { IsIconic(self.hwnd).as_bool() };
        if self.is_open && !iconic {
            self.close();
        } else {
            self.show(None);
        }
    }

    pub fn set_feedback(&mut self, msg: &str) {
        self.feedback = Some(msg.to_owned());
        self.repaint();
    }

    pub fn ready(&mut self) {
        self.ready = true;
        self.sent_icons.clear();
    }

    pub fn next_action(&self) -> Option<FlyoutAction> {
        self.actions.try_recv().ok()
    }

    pub fn sample(&mut self, stats: &NetworkStats) {
        let now = Instant::now();
        while self
            .samples
            .front()
            .is_some_and(|(at, _, _)| now.duration_since(*at) > Duration::from_secs(60))
        {
            self.samples.pop_front();
        }
        self.samples
            .push_back((now, stats.speed_down, stats.speed_up));
        self.repaint();
    }

    pub fn repaint(&self) {
        if self.ready && self.is_open && !self.pending_refresh.replace(true) {
            unsafe {
                let _ = PostMessageW(self.hwnd, WM_DASHBOARD_REFRESH, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn render(&mut self, tracker: &NetworkTracker, pending: &HashSet<String>) {
        self.pending_refresh.set(false);
        if !self.is_open || unsafe { IsIconic(self.hwnd).as_bool() } {
            return;
        }
        let mut data = json!({
            "tab": self.active_tab,
            "admin": is_admin(),
            "feedback": self.feedback.take(),
            "pending": pending,
            "network": DataSaverManager::get_display_network_name(&tracker.active_adapter),
            "adapter": tracker.active_adapter,
        });
        let config = &tracker.config;
        match self.active_tab {
            FlyoutTab::Overview => {
                let stats = tracker.get_stats();
                let usage = |mb| format_usage(mb, &config.unit_mode).2;
                let now = Instant::now();
                let samples: Vec<_> = self
                    .samples
                    .iter()
                    .map(|(at, down, up)| (down, up, now.duration_since(*at).as_secs_f32()))
                    .filter(|(_, _, age)| *age <= 60.0)
                    .collect();
                data["usage"] = json!({
                    "today": usage(stats.mb_total),
                    "received": usage(stats.mb_recv),
                    "sent": usage(stats.mb_sent),
                    "download": stats.speed_down_str,
                    "upload": stats.speed_up_str,
                    "samples": samples,
                });
                data["limit"] = json!(config.top_apps_limit);
                data["allAdapters"] = json!(config.track_mode == "all");
                data["blocked"] = json!(tracker.blocked_apps.len());
                data["apps"] = self.app_rows(tracker);
                if let Some(alert) = tracker
                    .active_alerts
                    .values()
                    .max_by(|a, b| a.timestamp.total_cmp(&b.timestamp))
                {
                    data["alert"] = json!({
                        "name": alert.name, "pid": alert.pid, "critical": alert.is_critical,
                        "mb": alert.mb_downloaded, "speed": alert.speed_str,
                    });
                }
            }
            FlyoutTab::DataSaver => {
                let (peers_off, _) = DataSaverManager::get_delivery_optimization_status();
                let (metered, _, _) = DataSaverManager::get_metered_status(false);
                let (restricted, bits, _) = DataSaverManager::get_bits_status();
                data["saver"] = json!({
                    "peersOff": peers_off, "metered": metered, "restricted": restricted, "bits": bits,
                    "autoCut": config.auto_cut_enabled, "delay": config.auto_cut_inactive_sec,
                    "targets": tracker.auto_cut_targets(),
                });
            }
            FlyoutTab::Settings => {
                data["settings"] = json!({
                    "pill": config.show_taskbar_pill, "units": config.unit_mode,
                    "alerts": config.heavy_download_alert_enabled, "threshold": config.heavy_download_threshold_mb,
                    "window": config.heavy_download_window_sec, "mode": config.track_mode,
                    "autostart": config.start_with_windows,
                });
            }
            FlyoutTab::About => {
                data["version"] = json!(env!("CARGO_PKG_VERSION"));
                data["directory"] = json!(tracker.data_dir.to_string_lossy());
            }
        }
        let _ = self
            .view
            .evaluate_script(&format!("window.receive?.({data})"));
    }

    fn app_rows(&mut self, tracker: &NetworkTracker) -> Value {
        let mut rows = Vec::new();
        for app in tracker.get_top_apps(-1) {
            let mut row = json!({
                "name": app.name, "day": app.day_mb, "total": app.day_str, "percent": app.percent,
                "speed": app.speed, "rate": app.speed_str, "critical": app.is_critical,
                "blocked": app.is_blocked, "cut": app.is_net_cut, "automatic": app.is_auto_cut,
            });
            // Send each executable icon once, without exposing paths to the document.
            if !app.paths.is_empty() && self.sent_icons.insert(app.name.clone()) {
                if let Some(icon) = app.paths.iter().find_map(|path| get_cached_exe_icon(path)) {
                    row["icon"] =
                        json!([icon.width, icon.height, base64_encode(&icon.bgra_premul)]);
                }
            }
            rows.push(row);
        }
        Value::Array(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, RegisterClassW,
        TranslateMessage, MSG, PM_REMOVE, WNDCLASSW,
    };

    #[test]
    fn dashboard_accepts_only_known_commands_and_targets() {
        let mut tracker = NetworkTracker::with_data_dir(
            Config::default(),
            std::env::temp_dir().join("bandpill-command-tests"),
        );
        tracker.app_day_bytes.insert("Example".into(), 100);
        tracker.app_day_bytes.insert("Windows System".into(), 50);
        let parse = serde_json::from_str::<FlyoutAction>;
        assert_eq!(
            parse(r#"{"action":"switchTab","value":"dataSaver"}"#).unwrap(),
            FlyoutAction::SwitchTab(FlyoutTab::DataSaver)
        );
        assert!(parse(r#"{"action":"unknown"}"#).is_err());
        assert!(parse(r#"{"action":"setTopAppsLimit","value":5}"#)
            .unwrap()
            .allowed(&tracker));
        assert!(!FlyoutAction::SetTopAppsLimit(1000).allowed(&tracker));
        assert!(!FlyoutAction::SetTrackMode("invalid".into()).allowed(&tracker));
        assert!(FlyoutAction::CutAppNetwork("Example".into()).allowed(&tracker));
        assert!(!FlyoutAction::KillApp("Windows System".into()).allowed(&tracker));
        assert!(!FlyoutAction::StopAndBlockApp("Missing".into()).allowed(&tracker));
        assert!(!FlyoutAction::KillProcess(42).allowed(&tracker));
        tracker
            .running_app_names
            .insert(r"C:\Test\custom.exe".into(), "Custom Tool".into());
        assert!(FlyoutAction::ToggleAutoCutApp("Custom Tool".into()).allowed(&tracker));
        assert!(!FlyoutAction::ToggleAutoCutApp("Example".into()).allowed(&tracker));
        assert!(!FlyoutAction::ToggleAutoCutApp("Windows System".into()).allowed(&tracker));
        tracker.running_app_names.clear();
        assert!(!FlyoutAction::ToggleAutoCutApp("Custom Tool".into()).allowed(&tracker));
        tracker
            .config
            .auto_cut_inactive_apps
            .push("Custom Tool".into());
        assert!(FlyoutAction::ToggleAutoCutApp("Custom Tool".into()).allowed(&tracker));
    }

    fn receive(view: &FluentFlyout) -> FlyoutAction {
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            if let Some(action) = view.next_action() {
                return action;
            }
            assert!(
                Instant::now() < deadline,
                "WebView2 did not post the expected action"
            );
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    #[ignore = "requires an interactive Windows session with WebView2"]
    fn dashboard_webview_round_trip() {
        unsafe extern "system" fn window_proc(
            hwnd: HWND,
            msg: u32,
            w: WPARAM,
            l: LPARAM,
        ) -> windows::Win32::Foundation::LRESULT {
            DefWindowProcW(hwnd, msg, w, l)
        }
        let class = to_wide_chars(FLYOUT_CLASS_NAME);
        let instance = unsafe { GetModuleHandleW(None).unwrap().into() };
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        assert_ne!(unsafe { RegisterClassW(&wc) }, 0);
        let dir = std::env::temp_dir().join(format!("bandpill-view-test-{}", std::process::id()));
        let mut view = FluentFlyout::with_profile(instance, dir.join("WebView2")).unwrap();
        let mut tracker = NetworkTracker::with_data_dir(Config::default(), dir);
        tracker.today_recv = 1024 * 1024;
        tracker
            .running_app_names
            .insert(r"C:\Example\reader.exe".into(), "Document Viewer".into());
        tracker
            .running_app_names
            .insert(r"C:\Example\player.exe".into(), "Media Player".into());
        tracker
            .config
            .auto_cut_inactive_apps
            .push("Closed App".into());
        tracker
            .app_day_bytes
            .insert("Test <app>".into(), tracker.today_recv);
        assert_eq!(receive(&view), FlyoutAction::Ready);
        // Leave the native window hidden. Exercise the actual HTML and IPC without dispatching side effects.
        view.ready();
        view.is_open = true;
        view.sample(&tracker.get_stats());
        for (tab, check, next) in [
            (
                FlyoutTab::Overview,
                r#"$("today").textContent === "1 MB" && document.querySelector(".name").textContent === "Test <app>""#,
                FlyoutTab::DataSaver,
            ),
            (
                FlyoutTab::DataSaver,
                r#"$("targets").children.length === 3 && $("running-apps").textContent === "Running (2)""#,
                FlyoutTab::Settings,
            ),
            (
                FlyoutTab::Settings,
                r#"$("units").value === "MB""#,
                FlyoutTab::About,
            ),
            (
                FlyoutTab::About,
                r#"$("version").textContent.startsWith("Version")"#,
                FlyoutTab::Overview,
            ),
        ] {
            view.active_tab = tab;
            view.render(&tracker, &HashSet::new());
            if tab == FlyoutTab::DataSaver {
                view.view
                    .evaluate_script(
                        r#"
                    $("target-query").value = "READER.exe";
                    $("target-query").dispatchEvent(new Event("input"));
                    const results = document.querySelectorAll('#targets label:not([hidden])');
                    if (results.length === 1) results[0].querySelector("input").click();
                    else post("close");
                "#,
                    )
                    .unwrap();
                assert_eq!(
                    receive(&view),
                    FlyoutAction::ToggleAutoCutApp("Document Viewer".into())
                );
            }
            let destination = serde_json::to_string(&next).unwrap();
            view.view.evaluate_script(&format!(r#"if ({check}) document.querySelector('[data-tab={destination}]').click(); else post("close")"#)).unwrap();
            assert_eq!(receive(&view), FlyoutAction::SwitchTab(next));
        }
        let hwnd = view.hwnd;
        drop(view);
        unsafe { DestroyWindow(hwnd).unwrap() };
    }
}
