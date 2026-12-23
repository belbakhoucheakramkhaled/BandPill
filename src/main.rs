#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ptr;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowRect, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetTimer, SetWindowPos, TranslateMessage, IDC_ARROW, MINMAXINFO, MSG,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_DEFERERASE,
    SWP_NOACTIVATE, SWP_NOCOPYBITS, SWP_NOSIZE, SWP_NOZORDER, WM_CANCELMODE, WM_CAPTURECHANGED,
    WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER,
    WM_USER, WNDCLASSEXW, WS_OVERLAPPED,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_BG_RESULT: u32 = WM_USER + 102;
const VK_ESCAPE: usize = 0x1B;

static WM_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

use bandpill::config::{load_config, set_autostart};
use bandpill::datasaver::DataSaverManager;
use bandpill::ipc::{
    check_or_wake_instance, request_existing_exit_if_standard, start_ipc_server,
    try_acquire_single_instance, IpcCommand, WM_EXIT_STANDARD, WM_IPC_NOTIFY, WM_WAKE_FALLBACK,
};
use bandpill::net::process::{block_program_network, running_app_names, unblock_program_network};
use bandpill::tracker::{app_names_match, AlertData, AutoCutOp, NetworkTracker};
use bandpill::ui::admin_dialog::{AdminDialogAction, AdminPromptDialog, ADMIN_DIALOG_CLASS_NAME};
use bandpill::ui::flyout::{
    FluentFlyout, FlyoutAction, FlyoutTab, FLYOUT_CLASS_NAME, WM_DASHBOARD_ACTION,
    WM_DASHBOARD_REFRESH,
};
use bandpill::ui::pill::{
    TaskbarPillWidget, PILL_CLASS_NAME, PILL_CMD_APPLY_ALL, PILL_CMD_BITS, PILL_CMD_DASHBOARD,
    PILL_CMD_DATASAVER, PILL_CMD_EXIT, PILL_CMD_HIDE, PILL_CMD_LOCK, PILL_CMD_METERED,
    PILL_CMD_RESET, PILL_CMD_STOP_UPDATE,
};
use bandpill::ui::toast::{
    AlertToastWindow, ToastAction, TOAST_CLASS_NAME, TOAST_DISMISS_TIMER_ID,
};
use bandpill::ui::tray::{
    TrayManager, CMD_APPLY_ALL_PROTECTIONS, CMD_EXIT, CMD_KILL_BITS, CMD_OPEN_DASHBOARD,
    CMD_OPEN_DATASAVER, CMD_RESET_TODAY, CMD_STOP_UPDATE_UPLOADS, CMD_TOGGLE_METERED,
    CMD_TOGGLE_PILL, WM_TRAY_ICON,
};
use bandpill::utils::{is_admin, restart_as_admin, to_wide_chars};

const MSG_CLASS_NAME: &str = "BandPillMsgClass";
const APP_SCAN: &str = "running_apps";

thread_local! {
    static APP_INSTANCE: RefCell<Option<*mut App>> = const { RefCell::new(None) };
}

pub enum BgResult {
    RunningApps(HashMap<String, String>),
    DataSaver {
        op_key: String,
        notify_tray: bool,
        title: String,
        message: String,
    },
    CutNetwork {
        op_key: String,
        app_name: String,
        paths: Vec<String>,
        is_auto: bool,
        ok: bool,
        message: String,
    },
    RestoreNetwork {
        op_key: String,
        app_name: String,
        is_auto: bool,
        ok: bool,
        message: String,
    },
}

pub struct App {
    pub tracker: NetworkTracker,
    pub msg_hwnd: HWND,
    pub tray: TrayManager,
    pub pill: TaskbarPillWidget,
    pub flyout: FluentFlyout,
    pub active_toast: Option<AlertToastWindow>,
    pub admin_dialog: Option<AdminPromptDialog>,
    pub ipc_rx: Receiver<IpcCommand>,
    pub bg_tx: Sender<BgResult>,
    pub bg_rx: Receiver<BgResult>,
    pub in_flight_ops: HashSet<String>,
    last_app_scan: Option<Instant>,
    exit_pending: bool,
    pub cycle_count: u64,
    pub h_instance: HINSTANCE,
}

impl App {
    pub fn new(
        h_instance: HINSTANCE,
        ipc_rx: Receiver<IpcCommand>,
        flyout: FluentFlyout,
    ) -> Box<Self> {
        let config = load_config();
        let mut tracker = NetworkTracker::new(config);

        let is_admin_user = is_admin();
        // Recover any apps left auto-cut by an unexpected crash/reboot
        if is_admin_user && !tracker.auto_cut_active_apps.is_empty() {
            tracker.restore_all_auto_cut_apps();
        }

        // Create message-only receiver window
        let wide_class = to_wide_chars(MSG_CLASS_NAME);
        let wide_title = to_wide_chars("MsgReceiver");
        let msg_hwnd = unsafe {
            CreateWindowExW(
                windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                PCWSTR(wide_class.as_ptr()),
                PCWSTR(wide_title.as_ptr()),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                h_instance,
                None,
            )
            .unwrap_or(HWND(ptr::null_mut()))
        };

        let mut tray = TrayManager::new(msg_hwnd);
        if tracker.config.show_tray_icon {
            tray.init(&tracker.config.unit_mode);
        }

        let pill = TaskbarPillWidget::new(h_instance, &tracker.config);

        let admin_dialog = if !is_admin_user && !tracker.config.suppress_admin_prompt {
            Some(AdminPromptDialog::new(h_instance))
        } else {
            None
        };

        let (bg_tx, bg_rx) = channel::<BgResult>();

        let mut app = Box::new(Self {
            tracker,
            msg_hwnd,
            tray,
            pill,
            flyout,
            active_toast: None,
            admin_dialog,
            ipc_rx,
            bg_tx,
            bg_rx,
            in_flight_ops: HashSet::new(),
            last_app_scan: None,
            exit_pending: false,
            cycle_count: 0,
            h_instance,
        });

        // Set 1-second update timer
        unsafe {
            let _ = SetTimer(msg_hwnd, 1, 1000, None);
        }

        // Pre-warm DataSaver metered connection cache in background
        DataSaverManager::warm_cache();

        // Show flyout on initial start so user immediately sees the tracker
        app.flyout.show(Some(FlyoutTab::Overview));
        app.tick();

        app
    }

    pub fn spawn_bg_task<F>(&mut self, op_key: &str, f: F) -> bool
    where
        F: FnOnce() -> BgResult + Send + 'static,
    {
        if !self.in_flight_ops.insert(op_key.to_string()) {
            return false;
        }
        let tx = self.bg_tx.clone();
        let hwnd_raw = self.msg_hwnd.0 as usize;
        std::thread::spawn(move || {
            let res = f();
            let _ = tx.send(res);
            let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
            if !hwnd.is_invalid() {
                unsafe {
                    let _ = PostMessageW(hwnd, WM_BG_RESULT, WPARAM(0), LPARAM(0));
                }
            }
        });
        true
    }

    fn refresh_running_apps(&mut self) {
        if self.in_flight_ops.contains(APP_SCAN)
            || self
                .last_app_scan
                .is_some_and(|last| last.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.last_app_scan = Some(Instant::now());
        let previous = self.tracker.running_app_names.clone();
        self.spawn_bg_task(APP_SCAN, move || {
            BgResult::RunningApps(running_app_names(&previous))
        });
    }

    pub fn process_bg_results(&mut self) {
        let mut needs_repaint = false;
        while let Ok(res) = self.bg_rx.try_recv() {
            match res {
                BgResult::RunningApps(apps) => {
                    self.in_flight_ops.remove(APP_SCAN);
                    self.tracker.running_app_names = apps;
                    needs_repaint |= self.flyout.active_tab == FlyoutTab::DataSaver;
                }
                BgResult::DataSaver {
                    op_key,
                    notify_tray,
                    title,
                    message,
                } => {
                    self.in_flight_ops.remove(&op_key);
                    self.flyout.set_feedback(&message);
                    if notify_tray && self.tracker.config.show_tray_icon {
                        self.tray.show_notification(&title, &message);
                    }
                    needs_repaint = true;
                }
                BgResult::CutNetwork {
                    op_key,
                    app_name,
                    paths,
                    is_auto,
                    ok,
                    message,
                } => {
                    self.in_flight_ops.remove(&op_key);
                    self.tracker.apply_cut_result(&app_name, paths, is_auto, ok);
                    if ok
                        && is_auto
                        && (!self.tracker.config.auto_cut_enabled
                            || !self.tracker.is_app_auto_cut_enabled(&app_name))
                    {
                        // The user deselected this app while the background operation was running.
                        self.spawn_restore_network(app_name.clone(), true);
                    }
                    if ok {
                        if let Some(toast) = self.active_toast.as_ref() {
                            if app_names_match(&toast.alert.name, &app_name) {
                                if let Some(mut t) = self.active_toast.take() {
                                    t.close();
                                }
                            }
                        }
                    }
                    if !is_auto || !ok {
                        self.flyout.set_feedback(&message);
                    }
                    needs_repaint = true;
                }
                BgResult::RestoreNetwork {
                    op_key,
                    app_name,
                    is_auto,
                    ok,
                    message,
                } => {
                    self.in_flight_ops.remove(&op_key);
                    self.tracker.apply_restore_result(&app_name, ok);
                    if !is_auto || !ok {
                        self.flyout.set_feedback(&message);
                    }
                    needs_repaint = true;
                }
            }
        }
        if self.exit_pending && !self.network_change_pending() {
            self.exit_app();
            return;
        }
        if needs_repaint && self.flyout.is_open {
            self.flyout.repaint();
        }
    }

    fn spawn_cut_network(&mut self, app_name: String, auto_paths: Option<Vec<String>>) {
        let is_auto = auto_paths.is_some();
        let paths = auto_paths.unwrap_or_else(|| self.tracker.resolve_app_paths(&app_name));
        if paths.is_empty() {
            if !is_auto {
                self.flyout.set_feedback(&format!(
                    "Cannot cut network for {}: No executable path identified.",
                    app_name
                ));
            }
            return;
        }
        let op_key = format!("net:{}", app_name.to_lowercase());
        if !is_auto {
            self.flyout
                .set_feedback(&format!("Cutting network for {}...", app_name));
        }
        let op_key_clone = op_key.clone();
        self.spawn_bg_task(&op_key, move || {
            let (ok, message) = block_program_network(&paths, &app_name);
            BgResult::CutNetwork {
                op_key: op_key_clone,
                app_name,
                paths,
                is_auto,
                ok,
                message,
            }
        });
    }

    pub fn spawn_restore_network(&mut self, app_name: String, is_auto: bool) {
        let rule_names = self.tracker.matching_cut_rule_names(&app_name);
        let op_key = format!("net:{}", app_name.to_lowercase());
        if !is_auto {
            self.flyout
                .set_feedback(&format!("Restoring network for {}...", app_name));
        }
        let op_key_clone = op_key.clone();
        self.spawn_bg_task(&op_key, move || {
            let mut all_ok = true;
            let mut last_msg = format!("Restored internet connection for {}.", app_name);
            for rule_app in &rule_names {
                let (ok, msg) = unblock_program_network(rule_app);
                if !ok {
                    all_ok = false;
                    last_msg = msg;
                }
            }
            BgResult::RestoreNetwork {
                op_key: op_key_clone,
                app_name,
                is_auto,
                ok: all_ok,
                message: last_msg,
            }
        });
    }

    pub fn spawn_datasaver_op(&mut self, op_key: &str, notify_tray: bool, pending_msg: &str) {
        if self.in_flight_ops.contains(op_key) {
            return;
        }
        self.flyout.set_feedback(pending_msg);
        let op = op_key.to_string();
        let op_clone = op.clone();
        self.spawn_bg_task(&op, move || {
            let message = match op_clone.as_str() {
                "ds:apply_all" => {
                    let ok = DataSaverManager::apply_all_protections();
                    if ok {
                        "Applied all 3 bandwidth leak protections!".to_string()
                    } else {
                        "Some protections could not be applied (UAC cancelled or Ethernet metered requires Windows Settings).".to_string()
                    }
                }
                "ds:stop_p2p" => {
                    let ok = DataSaverManager::disable_delivery_optimization();
                    if ok {
                        "Disabled Delivery Optimization P2P uploads.".to_string()
                    } else {
                        "Failed to disable Delivery Optimization (Administrator access required).".to_string()
                    }
                }
                "ds:toggle_metered" => {
                    let (is_met, _, _) = DataSaverManager::refresh_metered_status_sync();
                    let target = !is_met;
                    let ok = DataSaverManager::toggle_metered_connection(target);
                    let state_str = if target { "Metered" } else { "Unrestricted" };
                    if ok {
                        format!("Set active network to {}.", state_str)
                    } else {
                        format!(
                            "Could not set {} (Ethernet metered mode is protected by Windows — use Network Settings).",
                            state_str
                        )
                    }
                }
                "ds:kill_bits" => {
                    let ok = DataSaverManager::kill_and_restrict_bits();
                    if ok {
                        "Terminated BITS service and set startup to Manual.".to_string()
                    } else {
                        "Failed to restrict BITS service (Administrator access required).".to_string()
                    }
                }
                _ => "Action completed.".to_string(),
            };
            BgResult::DataSaver {
                op_key: op_clone,
                notify_tray,
                title: "Data Saver".to_string(),
                message,
            }
        });
    }

    pub fn process_ipc_commands(&mut self) {
        while let Ok(cmd) = self.ipc_rx.try_recv() {
            match cmd {
                IpcCommand::Wake | IpcCommand::Show => {
                    self.flyout.show(Some(FlyoutTab::Overview));
                }
                IpcCommand::ShowTab(tab_name) => {
                    let tab = if tab_name == "datasaver" {
                        FlyoutTab::DataSaver
                    } else {
                        FlyoutTab::Overview
                    };
                    self.flyout.show(Some(tab));
                }
            }
        }
    }

    pub fn tick(&mut self) {
        // 0. Drain any completed async background operations
        let quitting = self.exit_pending;
        self.process_bg_results();
        if quitting {
            return;
        }

        // 1. Process pending IPC commands
        self.process_ipc_commands();

        // 2. Network tracking cycle & non-blocking Auto-Cut planning
        let alerts = self.tracker.update_cycle();
        if self.tracker.config.auto_cut_enabled
            && !self.tracker.config.auto_cut_inactive_apps.is_empty()
            && is_admin()
        {
            self.refresh_running_apps();
        }
        let auto_cut_ops = self.tracker.plan_inactive_app_ops();
        for op in auto_cut_ops {
            match op {
                AutoCutOp::Cut(app_name, paths) => {
                    self.spawn_cut_network(app_name, Some(paths));
                }
                AutoCutOp::Restore(app_name) => {
                    self.spawn_restore_network(app_name, true);
                }
            }
        }
        let stats = self.tracker.get_stats();

        // 3. Update System Tray
        if self.tracker.config.show_tray_icon {
            self.tray.update(&stats, &self.tracker.config.unit_mode);
        }

        // 4. Update Taskbar Pill
        if self.tracker.config.show_taskbar_pill {
            self.pill
                .update_usage(stats.mb_total, &self.tracker.config.unit_mode);
        }

        // Keep a minute of rates even when the dashboard is hidden.
        self.flyout.sample(&stats);

        // 6. Fire newly triggered alerts
        for alert in alerts {
            self.show_toast(alert);
        }

        // 7. Periodic state save every 10 seconds & keep pill above taskbar every 5 seconds
        self.cycle_count += 1;
        if self.cycle_count.is_multiple_of(5)
            && self.tracker.config.show_taskbar_pill
            && !self.flyout.is_open
            && self.admin_dialog.is_none()
        {
            self.pill.keep_above_taskbar();
        }
        if self.cycle_count.is_multiple_of(10) {
            self.tracker.save_state();
        }
    }

    pub fn show_toast(&mut self, alert: AlertData) {
        if let Some(mut t) = self.active_toast.take() {
            t.close();
        }
        self.active_toast = Some(AlertToastWindow::new(self.h_instance, alert));
    }

    fn dismiss_toast_for(&mut self, pid: u32) {
        if self
            .active_toast
            .as_ref()
            .is_some_and(|toast| toast.alert.pid == pid)
        {
            self.active_toast.take();
        }
    }

    pub fn reset_today(&mut self) {
        self.tracker.reset_today();
        let stats = self.tracker.get_stats();
        if self.tracker.config.show_tray_icon {
            self.tray.update(&stats, &self.tracker.config.unit_mode);
        }
        self.pill
            .update_usage(stats.mb_total, &self.tracker.config.unit_mode);
        self.flyout.set_feedback("Reset today's counter to 0 MB.");
    }

    pub fn toggle_pill(&mut self) {
        self.tracker.config.show_taskbar_pill = !self.tracker.config.show_taskbar_pill;
        self.pill.set_visible(self.tracker.config.show_taskbar_pill);
        self.tracker.save_config();
        self.flyout.repaint();
    }

    fn network_change_pending(&self) -> bool {
        self.in_flight_ops.iter().any(|op| op.starts_with("net:"))
    }

    pub fn exit_app(&mut self) {
        // Wait for operations that can install persistent firewall rules before
        // restoring Auto-Cut. Otherwise a late completion can strand a block.
        if self.network_change_pending() {
            self.exit_pending = true;
            self.flyout
                .set_feedback("Finishing network changes before quitting...");
            self.flyout.repaint();
            return;
        }
        self.exit_pending = false;
        if is_admin() && !self.tracker.auto_cut_active_apps.is_empty() {
            self.tracker.restore_all_auto_cut_apps();
        }
        self.tracker.save_state();
        self.tray.cleanup();
        if let Some(mut t) = self.active_toast.take() {
            t.close();
        }
        if let Some(mut d) = self.admin_dialog.take() {
            d.close();
        }
        self.pill.set_visible(false);
        self.flyout.close();
        unsafe {
            PostQuitMessage(0);
        }
    }
}

// ----------------------------------------------------------------------------
// Window Procedures
// ----------------------------------------------------------------------------

unsafe extern "system" fn msg_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if (*app_ptr).pill.is_mouse_down || (*app_ptr).pill.is_dragging {
                        return;
                    }
                    (*app_ptr).tick();
                }
            });
            LRESULT(0)
        }
        WM_BG_RESULT => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    (*app_ptr).process_bg_results();
                }
            });
            LRESULT(0)
        }
        WM_IPC_NOTIFY => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    (*app_ptr).process_ipc_commands();
                }
            });
            LRESULT(0)
        }
        WM_EXIT_STANDARD => {
            if !is_admin() {
                APP_INSTANCE.with(|cell| {
                    if let Some(app) = *cell.borrow() {
                        (*app).exit_app();
                    }
                });
            }
            LRESULT(0)
        }
        WM_WAKE_FALLBACK => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    (*app_ptr).flyout.show(Some(FlyoutTab::Overview));
                }
            });
            LRESULT(0)
        }
        WM_TRAY_ICON => {
            let event = (lparam.0 & 0xffff) as u32;
            if event == windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP {
                APP_INSTANCE.with(|cell| {
                    if let Some(app_ptr) = *cell.borrow() {
                        (*app_ptr).flyout.toggle();
                    }
                });
            } else if event == windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP {
                APP_INSTANCE.with(|cell| {
                    if let Some(app_ptr) = *cell.borrow() {
                        let pill_vis = (*app_ptr).tracker.config.show_taskbar_pill;
                        let cmd = (*app_ptr).tray.show_menu(pill_vis);
                        handle_tray_command(app_ptr, cmd);
                    }
                });
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        m if m != 0 && m == WM_TASKBAR_CREATED.load(Ordering::Relaxed) => {
            // Re-add system tray icon automatically after explorer.exe restarts
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if (*app_ptr).tracker.config.show_tray_icon {
                        let stats = (*app_ptr).tracker.get_stats();
                        (*app_ptr)
                            .tray
                            .reinit(&stats, &(*app_ptr).tracker.config.unit_mode);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn handle_tray_command(app: *mut App, cmd: u32) {
    match cmd {
        CMD_OPEN_DASHBOARD => (*app).flyout.show(Some(FlyoutTab::Overview)),
        CMD_OPEN_DATASAVER => (*app).flyout.show(Some(FlyoutTab::DataSaver)),
        CMD_APPLY_ALL_PROTECTIONS => {
            (*app).spawn_datasaver_op(
                "ds:apply_all",
                true,
                "Applying all 3 bandwidth protections...",
            );
        }
        CMD_STOP_UPDATE_UPLOADS => {
            (*app).spawn_datasaver_op(
                "ds:stop_p2p",
                true,
                "Disabling Delivery Optimization P2P uploads...",
            );
        }
        CMD_TOGGLE_METERED => {
            (*app).spawn_datasaver_op(
                "ds:toggle_metered",
                true,
                "Updating metered connection mode...",
            );
        }
        CMD_KILL_BITS => {
            (*app).spawn_datasaver_op(
                "ds:kill_bits",
                true,
                "Stopping & restricting BITS service...",
            );
        }
        CMD_RESET_TODAY => (*app).reset_today(),
        CMD_TOGGLE_PILL => (*app).toggle_pill(),
        CMD_EXIT => (*app).exit_app(),
        _ => {}
    }
}

unsafe extern "system" fn pill_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    let style = (*app_ptr).tracker.config.pill_style.clone();
                    (*app_ptr).pill.render_pill(hdc, &style);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    let is_interacting =
                        (*app_ptr).pill.is_mouse_down || (*app_ptr).pill.is_dragging;

                    if !is_interacting && !(*app_ptr).pill.is_hovered {
                        (*app_ptr).pill.is_hovered = true;
                        (*app_ptr).pill.repaint();
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                    }

                    if (*app_ptr).pill.is_mouse_down && !(*app_ptr).pill.locked {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let dx = pt.x - (*app_ptr).pill.drag_start_cursor.x;
                        let dy = pt.y - (*app_ptr).pill.drag_start_cursor.y;

                        if !(*app_ptr).pill.is_dragging && (dx.abs() > 3 || dy.abs() > 3) {
                            (*app_ptr).pill.is_dragging = true;
                        }

                        if (*app_ptr).pill.is_dragging {
                            let new_x = (*app_ptr).pill.drag_start_win.x + dx;
                            let new_y = (*app_ptr).pill.drag_start_win.y + dy;

                            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
                            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
                            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
                            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
                            let clamped_x =
                                new_x.clamp(vx, (vx + vw - (*app_ptr).pill.phys_width()).max(vx));
                            let clamped_y =
                                new_y.clamp(vy, (vy + vh - (*app_ptr).pill.phys_height()).max(vy));

                            if clamped_x != (*app_ptr).pill.current_x
                                || clamped_y != (*app_ptr).pill.current_y
                            {
                                (*app_ptr).pill.current_x = clamped_x;
                                (*app_ptr).pill.current_y = clamped_y;
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND(ptr::null_mut()),
                                    clamped_x,
                                    clamped_y,
                                    0,
                                    0,
                                    SWP_NOZORDER
                                        | SWP_NOSIZE
                                        | SWP_NOACTIVATE
                                        | SWP_NOCOPYBITS
                                        | SWP_DEFERERASE,
                                );
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if !(*app_ptr).pill.is_mouse_down
                        && !(*app_ptr).pill.is_dragging
                        && (*app_ptr).pill.is_hovered
                    {
                        (*app_ptr).pill.is_hovered = false;
                        (*app_ptr).pill.repaint();
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            if msg == WM_CANCELMODE {
                let _ = ReleaseCapture();
            }
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if (*app_ptr).pill.is_mouse_down || (*app_ptr).pill.is_dragging {
                        if (*app_ptr).pill.is_dragging {
                            let mut rect = RECT::default();
                            let _ = GetWindowRect(hwnd, &mut rect);
                            (*app_ptr).pill.current_x = rect.left;
                            (*app_ptr).pill.current_y = rect.top;
                            (*app_ptr).tracker.config.pill_x = rect.left;
                            (*app_ptr).tracker.config.pill_y = rect.top;
                            (*app_ptr).tracker.save_config();
                        }
                        (*app_ptr).pill.is_mouse_down = false;
                        (*app_ptr).pill.is_dragging = false;
                        (*app_ptr).pill.is_hovered = false;
                        (*app_ptr).pill.repaint();
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let _ = SetCapture(hwnd);
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let mut rect = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut rect);

                    (*app_ptr).pill.drag_start_cursor = pt;
                    (*app_ptr).pill.drag_start_win = POINT {
                        x: rect.left,
                        y: rect.top,
                    };
                    (*app_ptr).pill.current_x = rect.left;
                    (*app_ptr).pill.current_y = rect.top;
                    (*app_ptr).pill.is_mouse_down = true;
                    (*app_ptr).pill.is_dragging = false;
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    let was_dragging = (*app_ptr).pill.is_dragging;
                    (*app_ptr).pill.is_mouse_down = false;
                    if (*app_ptr).pill.is_dragging {
                        let mut rect = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut rect);
                        (*app_ptr).pill.current_x = rect.left;
                        (*app_ptr).pill.current_y = rect.top;
                        (*app_ptr).tracker.config.pill_x = rect.left;
                        (*app_ptr).tracker.config.pill_y = rect.top;
                        (*app_ptr).tracker.save_config();
                        (*app_ptr).pill.is_dragging = false;

                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let is_inside = pt.x >= rect.left
                            && pt.x < rect.right
                            && pt.y >= rect.top
                            && pt.y < rect.bottom;
                        if (*app_ptr).pill.is_hovered != is_inside {
                            (*app_ptr).pill.is_hovered = is_inside;
                            (*app_ptr).pill.repaint();
                        }
                        if is_inside {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                        }
                    } else {
                        (*app_ptr).flyout.toggle();
                    }

                    if was_dragging {
                        (*app_ptr).tick();
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    let cmd = (*app_ptr).pill.show_menu();
                    match cmd {
                        PILL_CMD_LOCK => {
                            (*app_ptr).pill.locked = !(*app_ptr).pill.locked;
                            (*app_ptr).tracker.config.pill_locked = (*app_ptr).pill.locked;
                            (*app_ptr).tracker.save_config();
                        }
                        PILL_CMD_DASHBOARD => (*app_ptr).flyout.show(Some(FlyoutTab::Overview)),
                        PILL_CMD_DATASAVER => (*app_ptr).flyout.show(Some(FlyoutTab::DataSaver)),
                        PILL_CMD_APPLY_ALL => {
                            (*app_ptr).spawn_datasaver_op(
                                "ds:apply_all",
                                true,
                                "Applying all 3 bandwidth protections...",
                            );
                        }
                        PILL_CMD_STOP_UPDATE => {
                            (*app_ptr).spawn_datasaver_op(
                                "ds:stop_p2p",
                                true,
                                "Disabling Delivery Optimization P2P uploads...",
                            );
                        }
                        PILL_CMD_METERED => {
                            (*app_ptr).spawn_datasaver_op(
                                "ds:toggle_metered",
                                true,
                                "Updating metered connection mode...",
                            );
                        }
                        PILL_CMD_BITS => {
                            (*app_ptr).spawn_datasaver_op(
                                "ds:kill_bits",
                                true,
                                "Stopping & restricting BITS service...",
                            );
                        }
                        PILL_CMD_RESET => (*app_ptr).reset_today(),
                        PILL_CMD_HIDE => (*app_ptr).toggle_pill(),
                        PILL_CMD_EXIT => (*app_ptr).exit_app(),
                        _ => {}
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    (*app_ptr).pill.update_dpi();
                }
            });
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    (*app_ptr).pill.repaint();
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn flyout_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_DASHBOARD_ACTION => {
            APP_INSTANCE.with(|cell| {
                if let Some(app) = *cell.borrow() {
                    while let Some(action) = (*app).flyout.next_action() {
                        if action.allowed(&(*app).tracker) {
                            handle_flyout_action(app, action);
                        }
                        (*app).flyout.repaint();
                    }
                }
            });
            LRESULT(0)
        }
        WM_DASHBOARD_REFRESH => {
            APP_INSTANCE.with(|cell| {
                if let Some(app) = *cell.borrow() {
                    if (*app).flyout.is_open && (*app).flyout.active_tab == FlyoutTab::DataSaver {
                        (*app).refresh_running_apps();
                    }
                    (*app).flyout.render(&(*app).tracker, &(*app).in_flight_ops);
                }
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_GETMINMAXINFO => {
            let mmi = lparam.0 as *mut MINMAXINFO;
            if !mmi.is_null() {
                APP_INSTANCE.with(|cell| {
                    if let Some(app_ptr) = *cell.borrow() {
                        let (min_w, min_h) = (*app_ptr).flyout.min_track_size_phys();
                        (*mmi).ptMinTrackSize.x = min_w;
                        (*mmi).ptMinTrackSize.y = min_h;
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // Standard tray-app behavior: clicking window 'X' hides dashboard to taskbar pill/tray
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    (*app_ptr).flyout.close();
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE {
                APP_INSTANCE.with(|cell| {
                    if let Some(app_ptr) = *cell.borrow() {
                        (*app_ptr).flyout.close();
                    }
                });
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let suggested = if lparam.0 != 0 {
                Some(*(lparam.0 as *const RECT))
            } else {
                None
            };
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    (*app_ptr).flyout.update_dpi(suggested);
                }
            });
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    (*app_ptr).flyout.refresh_theme();
                    (*app_ptr).pill.repaint();
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn handle_flyout_action(app: *mut App, action: FlyoutAction) {
    match action {
        FlyoutAction::Ready => (*app).flyout.ready(),
        FlyoutAction::Close => (*app).flyout.close(),
        FlyoutAction::SwitchTab(tab) => (*app).flyout.active_tab = tab,
        FlyoutAction::ToggleAutoCutApp(name) => {
            (*app).tracker.toggle_auto_cut_app(&name);
        }
        FlyoutAction::SetAutoCutInactiveSec(sec) => {
            (*app).tracker.set_auto_cut_inactive_sec(sec);
            (*app)
                .flyout
                .set_feedback(&format!("Inactivity delay set to {}s.", sec));
        }
        FlyoutAction::ToggleAutoCutMaster(enable) => {
            if enable && !is_admin() {
                (*app)
                    .flyout
                    .set_feedback("Auto-Cut requires running BandPill as Administrator.");
                return;
            }
            (*app).tracker.toggle_auto_cut_master(enable);
            let msg = if enable {
                "Auto-cut enabled for inactive apps."
            } else {
                "Auto-cut disabled."
            };
            (*app).flyout.set_feedback(msg);
        }
        FlyoutAction::SetTopAppsLimit(limit) => {
            (*app).tracker.config.top_apps_limit = limit;
            (*app).tracker.save_config();
        }
        FlyoutAction::CutAppNetwork(name) => {
            (*app).spawn_cut_network(name, None);
        }
        FlyoutAction::RestoreAppNetwork(name) => {
            (*app).spawn_restore_network(name, false);
        }
        FlyoutAction::KillApp(name) => {
            let (_, msg) = (*app).tracker.kill_app(&name);
            (*app).flyout.set_feedback(&msg);
        }
        FlyoutAction::StopAndBlockApp(name) => {
            let (_, msg) = (*app).tracker.stop_and_block_app(&name);
            (*app).flyout.set_feedback(&msg);
        }
        FlyoutAction::UnblockApp(name) => {
            let (_, msg) = (*app).tracker.unblock_app(&name);
            (*app).flyout.set_feedback(&msg);
        }
        FlyoutAction::UnblockAll => {
            (*app).tracker.unblock_all_apps();
            (*app).flyout.set_feedback("Unblocked all applications.");
        }
        FlyoutAction::KillProcess(pid) => {
            let (ok, msg) = (*app).tracker.kill_process(pid);
            if ok {
                (*app).dismiss_toast_for(pid);
            }
            (*app).flyout.set_feedback(&msg);
        }
        FlyoutAction::SnoozeAlert(pid) => {
            let app_name = (*app)
                .tracker
                .active_alerts
                .get(&pid)
                .map(|a| a.name.clone());
            (*app).tracker.snooze_process(pid, app_name.as_deref(), 900);
            (*app).dismiss_toast_for(pid);
            (*app).flyout.set_feedback("Alert snoozed for 15 minutes.");
        }
        FlyoutAction::ToggleAlertEnabled => {
            (*app).tracker.config.heavy_download_alert_enabled =
                !(*app).tracker.config.heavy_download_alert_enabled;
            (*app).tracker.save_config();
        }
        FlyoutAction::SetAlertThreshold(mb) => {
            (*app).tracker.config.heavy_download_threshold_mb = mb;
            (*app).tracker.save_config();
            (*app)
                .flyout
                .set_feedback(&format!("Alert threshold set to {} MB.", mb));
        }
        FlyoutAction::SetUnitMode(mode) => {
            (*app).tracker.config.unit_mode = mode;
            (*app).tracker.save_config();
            let stats = (*app).tracker.get_stats();
            if (*app).tracker.config.show_tray_icon {
                (*app).tray.update(&stats, &(*app).tracker.config.unit_mode);
            }
            (*app)
                .pill
                .update_usage(stats.mb_total, &(*app).tracker.config.unit_mode);
        }
        FlyoutAction::SetTrackMode(mode) => {
            (*app).tracker.config.track_mode = mode.clone();
            (*app).tracker.last_adapter_io.clear();
            (*app).tracker.save_config();
            let lbl = if mode == "all" {
                "All Non-Loopback Adapters"
            } else {
                "Physical Hardware Only"
            };
            (*app)
                .flyout
                .set_feedback(&format!("Adapter tracking mode: {}.", lbl));
        }
        FlyoutAction::TogglePill(show) => {
            (*app).tracker.config.show_taskbar_pill = show;
            (*app).pill.set_visible(show);
            (*app).tracker.save_config();
        }
        FlyoutAction::ToggleAutostart(enable) => {
            let exe_path = std::env::current_exe().unwrap_or_default();
            let cmd = format!("\"{}\"", exe_path.to_string_lossy());
            let ok = set_autostart(enable, Some(&cmd));
            if ok {
                (*app).tracker.config.start_with_windows = enable;
                (*app).tracker.save_config();
                let msg = if enable {
                    "Autostart enabled."
                } else {
                    "Autostart disabled."
                };
                (*app).flyout.set_feedback(msg);
            } else {
                (*app)
                    .flyout
                    .set_feedback("Failed to update Windows autostart registry key.");
            }
        }
        FlyoutAction::ResetToday => (*app).reset_today(),
        FlyoutAction::RestartAsAdmin => {
            if restart_as_admin() {
                (*app).exit_app();
            } else {
                (*app)
                    .flyout
                    .set_feedback("Elevation was cancelled or could not start.");
            }
        }
        FlyoutAction::ExitApp => (*app).exit_app(),
        FlyoutAction::ApplyAllProtections => {
            (*app).spawn_datasaver_op(
                "ds:apply_all",
                false,
                "Applying all 3 bandwidth leak protections...",
            );
        }
        FlyoutAction::StopDeliveryOptimization => {
            (*app).spawn_datasaver_op(
                "ds:stop_p2p",
                false,
                "Disabling Delivery Optimization P2P uploads...",
            );
        }
        FlyoutAction::OpenDeliveryOptimizationSettings => {
            DataSaverManager::open_delivery_optimization_settings();
        }
        FlyoutAction::ToggleMetered => {
            (*app).spawn_datasaver_op(
                "ds:toggle_metered",
                false,
                "Updating metered connection mode...",
            );
        }
        FlyoutAction::OpenNetworkSettings => {
            DataSaverManager::open_network_settings();
        }
        FlyoutAction::KillBits => {
            (*app).spawn_datasaver_op(
                "ds:kill_bits",
                false,
                "Terminating BITS service and setting startup to Manual...",
            );
        }
        FlyoutAction::OpenServicesMsc => {
            DataSaverManager::open_services_msc();
        }
    }
}

unsafe extern "system" fn toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if let Some(toast) = (*app_ptr).active_toast.as_ref() {
                        toast.render(hdc);
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if let Some(toast) = (*app_ptr).active_toast.as_mut() {
                        toast.update_hover(x, y);
                    }
                }
            });
            LRESULT(0)
        }
        msg if msg == WM_MOUSELEAVE => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if let Some(toast) = (*app_ptr).active_toast.as_mut() {
                        toast.clear_hover();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TOAST_DISMISS_TIMER_ID {
                APP_INSTANCE.with(|cell| {
                    if let Some(app_ptr) = *cell.borrow() {
                        let hovered = (*app_ptr)
                            .active_toast
                            .as_ref()
                            .is_some_and(|t| t.hover_btn != 0);
                        if !hovered {
                            if let Some(mut t) = (*app_ptr).active_toast.take() {
                                t.close();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE {
                APP_INSTANCE.with(|cell| {
                    if let Some(app_ptr) = *cell.borrow() {
                        if let Some(mut t) = (*app_ptr).active_toast.take() {
                            (*app_ptr).tracker.snooze_process(
                                t.alert.pid,
                                Some(&t.alert.name),
                                300,
                            );
                            t.close();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    let mut action = ToastAction::None;
                    if let Some(toast) = (*app_ptr).active_toast.as_ref() {
                        action = toast.handle_click(x, y);
                    }
                    match action {
                        ToastAction::CutNet(name, pid) => {
                            (*app_ptr).tracker.snooze_process(pid, Some(&name), 900);
                            (*app_ptr).tracker.active_alerts.remove(&pid);
                            (*app_ptr).spawn_cut_network(name, None);
                            if let Some(mut t) = (*app_ptr).active_toast.take() {
                                t.close();
                            }
                            if (*app_ptr).flyout.is_open {
                                (*app_ptr).flyout.repaint();
                            }
                        }
                        ToastAction::Kill(pid) => {
                            let (_ok, msg) = (*app_ptr).tracker.kill_process(pid);
                            (*app_ptr).flyout.set_feedback(&msg);
                            if let Some(mut t) = (*app_ptr).active_toast.take() {
                                t.close();
                            }
                        }
                        ToastAction::StopBits => {
                            (*app_ptr).spawn_datasaver_op(
                                "ds:kill_bits",
                                false,
                                "Stopping & restricting BITS service...",
                            );
                            (*app_ptr).flyout.show(Some(FlyoutTab::DataSaver));
                            if let Some(mut t) = (*app_ptr).active_toast.take() {
                                t.close();
                            }
                        }
                        ToastAction::Snooze(pid) => {
                            let app_name = (*app_ptr)
                                .active_toast
                                .as_ref()
                                .map(|t| t.alert.name.clone());
                            (*app_ptr)
                                .tracker
                                .snooze_process(pid, app_name.as_deref(), 900);
                            if let Some(mut t) = (*app_ptr).active_toast.take() {
                                t.close();
                            }
                        }
                        ToastAction::Close => {
                            if let Some(mut t) = (*app_ptr).active_toast.take() {
                                (*app_ptr).tracker.snooze_process(
                                    t.alert.pid,
                                    Some(&t.alert.name),
                                    300,
                                );
                                t.close();
                            }
                        }
                        ToastAction::None => {}
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn admin_dialog_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if let Some(dlg) = (*app_ptr).admin_dialog.as_ref() {
                        dlg.render(hdc);
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if let Some(dlg) = (*app_ptr).admin_dialog.as_mut() {
                        dlg.update_hover(x, y);
                    }
                }
            });
            LRESULT(0)
        }
        msg if msg == WM_MOUSELEAVE => {
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    if let Some(dlg) = (*app_ptr).admin_dialog.as_mut() {
                        dlg.clear_hover();
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE {
                APP_INSTANCE.with(|cell| {
                    if let Some(app_ptr) = *cell.borrow() {
                        handle_admin_dialog_action(app_ptr, AdminDialogAction::Close);
                    }
                });
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xffff) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
            APP_INSTANCE.with(|cell| {
                if let Some(app_ptr) = *cell.borrow() {
                    let mut action = AdminDialogAction::None;
                    if let Some(dlg) = (*app_ptr).admin_dialog.as_mut() {
                        action = dlg.handle_click(x, y);
                    }
                    handle_admin_dialog_action(app_ptr, action);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn handle_admin_dialog_action(app: *mut App, action: AdminDialogAction) {
    match action {
        AdminDialogAction::None => {}
        AdminDialogAction::ToggleDontRemind => {
            if let Some(dlg) = (*app).admin_dialog.as_mut() {
                dlg.dont_remind = !dlg.dont_remind;
                dlg.repaint();
            }
        }
        AdminDialogAction::Skip | AdminDialogAction::Close => {
            if let Some(mut dlg) = (*app).admin_dialog.take() {
                if dlg.dont_remind {
                    (*app).tracker.config.suppress_admin_prompt = true;
                    (*app).tracker.save_config();
                }
                dlg.close();
            }
        }
        AdminDialogAction::OpenAsAdmin => {
            if let Some(mut dlg) = (*app).admin_dialog.take() {
                let want_suppress = dlg.dont_remind;
                dlg.close();
                if restart_as_admin() {
                    if want_suppress {
                        (*app).tracker.config.suppress_admin_prompt = true;
                        (*app).tracker.save_config();
                    }
                    // Cleanly shut down current process (saves state, cleans tray icon, releases mutex)
                    (*app).exit_app();
                }
            }
        }
    }
}

fn register_classes(h_instance: HINSTANCE) {
    unsafe {
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let app_icon = LoadIconW(h_instance, PCWSTR(1 as _)).unwrap_or_default();

        // 1. Message-only window class
        let w_msg = to_wide_chars(MSG_CLASS_NAME);
        let wc_msg = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(msg_wnd_proc),
            hInstance: h_instance,
            hIcon: app_icon,
            hIconSm: app_icon,
            lpszClassName: PCWSTR(w_msg.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc_msg);

        // 2. Pill window class
        let w_pill = to_wide_chars(PILL_CLASS_NAME);
        let wc_pill = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(pill_wnd_proc),
            hInstance: h_instance,
            hIcon: app_icon,
            hIconSm: app_icon,
            hCursor: cursor,
            lpszClassName: PCWSTR(w_pill.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc_pill);

        // 3. Flyout window class
        let w_flyout = to_wide_chars(FLYOUT_CLASS_NAME);
        let wc_flyout = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(flyout_wnd_proc),
            hInstance: h_instance,
            hIcon: app_icon,
            hIconSm: app_icon,
            hCursor: cursor,
            lpszClassName: PCWSTR(w_flyout.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc_flyout);

        // 4. Toast window class
        let w_toast = to_wide_chars(TOAST_CLASS_NAME);
        let wc_toast = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(toast_wnd_proc),
            hInstance: h_instance,
            hIcon: app_icon,
            hIconSm: app_icon,
            hCursor: cursor,
            lpszClassName: PCWSTR(w_toast.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc_toast);

        // 5. Admin prompt dialog class
        let w_admin = to_wide_chars(ADMIN_DIALOG_CLASS_NAME);
        let wc_admin = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(admin_dialog_wnd_proc),
            hInstance: h_instance,
            hIcon: app_icon,
            hIconSm: app_icon,
            hCursor: cursor,
            lpszClassName: PCWSTR(w_admin.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc_admin);
    }
}

fn main() {
    // 1. Set Per-Monitor V2 DPI awareness for crisp Windows 11 rendering
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // 2. Single-instance enforcement via Windows Named Mutex (+ seamless elevated takeover)
    let is_restarted = std::env::args().any(|a| a == "--restarted-as-admin");
    let mut instance_guard = try_acquire_single_instance();

    if instance_guard.is_none() && (is_restarted || is_admin()) {
        if !is_restarted {
            // Elevated launch while standard instance is running -> ask standard instance to exit
            let _ = request_existing_exit_if_standard();
        }
        // Wait up to 3 seconds for previous instance to release the mutex cleanly
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            instance_guard = try_acquire_single_instance();
            if instance_guard.is_some() {
                break;
            }
        }
    }

    let Some(_single_instance_guard) = instance_guard else {
        let _ = check_or_wake_instance();
        println!("Existing instance notified and brought to foreground.");
        return;
    };

    // Register TaskbarCreated message for automatic tray icon recovery after explorer.exe restarts
    let w_tb = to_wide_chars("TaskbarCreated");
    let tb_msg = unsafe { RegisterWindowMessageW(PCWSTR(w_tb.as_ptr())) };
    WM_TASKBAR_CREATED.store(tb_msg, Ordering::Relaxed);

    // 3. Start local IPC server with instant Win32 message wakeup
    let (ipc_tx, ipc_rx) = channel::<IpcCommand>();
    let notify_hwnd = Arc::new(AtomicUsize::new(0));
    start_ipc_server(ipc_tx, notify_hwnd.clone());

    let h_instance = unsafe {
        GetModuleHandleW(None)
            .map(HINSTANCE::from)
            .unwrap_or(HINSTANCE(ptr::null_mut()))
    };
    register_classes(h_instance);

    // 4. Initialize application state
    let flyout = match FluentFlyout::new(h_instance) {
        Ok(view) => view,
        Err(err) => {
            use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
            let message = to_wide_chars(&format!("BandPill could not start the dashboard. Check that Microsoft Edge WebView2 Runtime is installed.\n\n{err}"));
            unsafe {
                MessageBoxW(
                    None,
                    PCWSTR(message.as_ptr()),
                    windows::core::w!("BandPill"),
                    MB_ICONERROR,
                );
            }
            return;
        }
    };
    let app = App::new(h_instance, ipc_rx, flyout);
    notify_hwnd.store(app.msg_hwnd.0 as usize, Ordering::SeqCst);
    let app_raw = Box::into_raw(app);

    APP_INSTANCE.with(|cell| {
        *cell.borrow_mut() = Some(app_raw);
    });

    // 5. Windows standard message loop
    unsafe {
        // Drain any early WebView2 events queued while Windows created the other windows.
        let _ = PostMessageW(
            (*app_raw).flyout.hwnd,
            WM_DASHBOARD_ACTION,
            WPARAM(0),
            LPARAM(0),
        );
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Clean up
    APP_INSTANCE.with(|cell| {
        // The WebView may synchronously dispatch native messages during teardown.
        let instance = cell.borrow_mut().take();
        if let Some(ptr) = instance {
            unsafe {
                let _ = Box::from_raw(ptr);
            }
        }
    });
}
