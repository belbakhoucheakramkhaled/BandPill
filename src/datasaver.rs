use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_LOCAL_MACHINE, KEY_READ,
};
use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceConfigW, QueryServiceStatus,
    QUERY_SERVICE_CONFIGW, SC_MANAGER_CONNECT, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS,
    SERVICE_RUNNING, SERVICE_STATUS,
};

use crate::utils::{
    encode_powershell_script, open_url_or_command, run_elevated_powershell, to_wide_chars,
};

const CREATE_NO_WINDOW: u32 = 0x08000000;

static METERED_CACHE: Mutex<Option<(bool, String, String, Instant)>> = Mutex::new(None);
static IS_METERED_FETCHING: AtomicBool = AtomicBool::new(false);

pub struct DataSaverManager;

impl DataSaverManager {
    // -------------------------------------------------------------
    // Step 1: Delivery Optimization (P2P Windows update uploads)
    // -------------------------------------------------------------
    pub fn get_delivery_optimization_status() -> (bool, String) {
        // 1. Check Policy Key in HKLM
        let subkey = to_wide_chars(r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization");
        let val_name = to_wide_chars("DODownloadMode");

        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY(ptr::null_mut());
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_ok()
            {
                let mut mode = 0u32;
                let mut len = std::mem::size_of::<u32>() as u32;

                let res = RegQueryValueExW(
                    hkey,
                    PCWSTR(val_name.as_ptr()),
                    None,
                    None,
                    Some(&mut mode as *mut u32 as *mut u8),
                    Some(&mut len),
                );
                let _ = RegCloseKey(hkey);

                if res.is_ok() {
                    if mode == 0 || mode == 99 || mode == 100 {
                        return (true, "Blocked (P2P Off)".to_string());
                    } else if mode == 1 {
                        return (false, "LAN Only".to_string());
                    } else {
                        return (false, format!("Uploading Active (Mode {})", mode));
                    }
                }
            }
        }

        // 2. Check DoSvc service state
        let (is_running, start_type) = query_win_service("DoSvc");
        if !is_running || start_type == 4
        /* Disabled */
        {
            return (true, "Service Inactive".to_string());
        }

        (false, "Active (P2P Uploads On)".to_string())
    }

    pub fn disable_delivery_optimization() -> bool {
        let script = r#"
            $ErrorActionPreference = 'Stop'
            try {
                New-Item -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization' -Force | Out-Null
                Set-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization' -Name 'DODownloadMode' -Value 0 -Type DWord -Force
                New-Item -Path 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\DeliveryOptimization' -Force -ErrorAction SilentlyContinue | Out-Null
                Set-ItemProperty -Path 'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\DeliveryOptimization' -Name 'DODownloadMode' -Value 0 -Type DWord -Force -ErrorAction SilentlyContinue
                $svc = Get-Service -Name 'DoSvc' -ErrorAction SilentlyContinue
                if ($svc -and $svc.Status -ne 'Stopped') {
                    Stop-Service -Name 'DoSvc' -Force -ErrorAction SilentlyContinue
                }
                Set-Service -Name 'DoSvc' -StartupType Manual -ErrorAction SilentlyContinue
                exit 0
            } catch {
                exit 1
            }
        "#;
        run_elevated_powershell(script)
    }

    pub fn open_delivery_optimization_settings() {
        open_url_or_command("ms-settings:delivery-optimization");
    }

    // -------------------------------------------------------------
    // Step 2: Metered Connection (stops background OS updates & telemetry)
    // -------------------------------------------------------------
    pub fn warm_cache() {
        Self::trigger_background_metered_fetch();
    }

    fn fetch_metered_status_sync() -> (bool, String, String) {
        let script = r#"
            [Console]::OutputEncoding = [Text.Encoding]::UTF8
            [Windows.Networking.Connectivity.NetworkInformation, Windows.Networking.Connectivity, ContentType=WindowsRuntime] | Out-Null;
            $p = [Windows.Networking.Connectivity.NetworkInformation]::GetInternetConnectionProfile();
            if ($p) {
                $c = $p.GetConnectionCost();
                Write-Output "PROFILE:$($p.ProfileName)";
                Write-Output "COST:$($c.NetworkCostType)";
            }
        "#;

        let encoded = encode_powershell_script(script);
        let Some(shell) = crate::utils::powershell_path() else {
            return (false, "Active Connection".into(), "Unknown".into());
        };
        let output = Command::new(shell)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-EncodedCommand",
                &encoded,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        let mut profile_name = "Active Connection".to_string();
        let mut cost_type = "Unrestricted".to_string();
        let mut is_metered = false;

        if let Ok(out) = output {
            let stdout = String::from_utf8_lossy(&out.stdout);
            for line in stdout.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("PROFILE:") {
                    profile_name = rest.to_string();
                } else if let Some(rest) = trimmed.strip_prefix("COST:") {
                    cost_type = rest.to_string();
                    let lower = cost_type.to_lowercase();
                    if lower == "fixed" || lower == "variable" || lower == "2" || lower == "3" {
                        is_metered = true;
                    }
                }
            }
        }

        if let Ok(mut guard) = METERED_CACHE.lock() {
            *guard = Some((
                is_metered,
                profile_name.clone(),
                cost_type.clone(),
                Instant::now(),
            ));
        }

        (is_metered, profile_name, cost_type)
    }

    fn trigger_background_metered_fetch() {
        if IS_METERED_FETCHING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            std::thread::spawn(|| {
                let _ = Self::fetch_metered_status_sync();
                IS_METERED_FETCHING.store(false, Ordering::SeqCst);
            });
        }
    }

    /// Resolves a user-friendly network display label: replaces generic "Wi-Fi" adapter names
    /// with the connected Wi-Fi SSID when available, while preserving Ethernet/Offline labels.
    pub fn resolve_display_network_name(active_adapter: &str, profile_name: &str) -> String {
        let trimmed_adapter = active_adapter.trim();
        if trimmed_adapter.is_empty() || trimmed_adapter.eq_ignore_ascii_case("none") {
            return "Offline".to_string();
        }
        let low = trimmed_adapter.to_lowercase();
        let is_wifi = low.contains("wi-fi") || low.contains("wifi") || low.contains("wireless");
        let trimmed_prof = profile_name.trim();
        if is_wifi
            && !trimmed_prof.is_empty()
            && !trimmed_prof.eq_ignore_ascii_case("active connection")
        {
            return trimmed_prof.to_string();
        }
        trimmed_adapter.to_string()
    }

    /// Returns the cached user-friendly network name (connected Wi-Fi SSID when on Wi-Fi).
    pub fn get_display_network_name(active_adapter: &str) -> String {
        let (_, profile_name, _) = Self::get_metered_status(false);
        Self::resolve_display_network_name(active_adapter, &profile_name)
    }

    /// Synchronously refreshes the WinRT metered cache (safe to call from background worker threads).
    pub fn refresh_metered_status_sync() -> (bool, String, String) {
        Self::fetch_metered_status_sync()
    }

    pub fn get_metered_status(force_refresh: bool) -> (bool, String, String) {
        if force_refresh {
            Self::trigger_background_metered_fetch();
        }

        if let Ok(guard) = METERED_CACHE.lock() {
            if let Some((is_metered, profile, cost, time)) = guard.as_ref() {
                if time.elapsed() < Duration::from_secs(30) {
                    return (*is_metered, profile.clone(), cost.clone());
                } else {
                    Self::trigger_background_metered_fetch();
                    return (*is_metered, profile.clone(), cost.clone());
                }
            }
        }

        // Cache not yet warm: trigger fetch and use fast 0ms registry check
        Self::trigger_background_metered_fetch();

        let subkey = to_wide_chars(
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\NetworkList\DefaultMediaCost",
        );
        let val_wifi = to_wide_chars("WiFi");
        let mut is_reg_metered = false;
        unsafe {
            let mut hkey = windows::Win32::System::Registry::HKEY(ptr::null_mut());
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_ok()
            {
                let mut mode = 0u32;
                let mut len = std::mem::size_of::<u32>() as u32;
                if RegQueryValueExW(
                    hkey,
                    PCWSTR(val_wifi.as_ptr()),
                    None,
                    None,
                    Some(&mut mode as *mut u32 as *mut u8),
                    Some(&mut len),
                )
                .is_ok()
                {
                    is_reg_metered = mode == 2;
                }
                let _ = RegCloseKey(hkey);
            }
        }

        let cost_str = if is_reg_metered {
            "Fixed"
        } else {
            "Unrestricted"
        };
        (
            is_reg_metered,
            "Active Connection".to_string(),
            cost_str.to_string(),
        )
    }

    pub fn build_metered_script(profile_name: &str, enable: bool) -> String {
        let cost_val = if enable { "Fixed" } else { "Unrestricted" };
        let media_val = if enable { 2 } else { 1 };
        let safe_prof = crate::utils::powershell_string(profile_name);
        let has_prof = !profile_name.trim().is_empty() && profile_name != "Active Connection";

        let wlan_block = if has_prof {
            format!(
                r#"
                $prof = {}
                & "$env:SystemRoot\System32\netsh.exe" wlan set profileparameter ('name=' + $prof) ('cost={}') | Out-Null
                if ($LASTEXITCODE -eq 0) {{ $applied = $true }}
                "#,
                safe_prof, cost_val
            )
        } else {
            String::new()
        };

        format!(
            r#"
            $applied = $false
            {wlan_block}
            $path = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\NetworkList\DefaultMediaCost'
            try {{
                Set-ItemProperty -Path $path -Name 'WiFi' -Value {media_val} -Type DWord -ErrorAction Stop
                Set-ItemProperty -Path $path -Name 'Ethernet' -Value {media_val} -Type DWord -ErrorAction Stop
                Set-ItemProperty -Path $path -Name 'Default' -Value {media_val} -Type DWord -ErrorAction Stop
                $applied = $true
            }} catch {{
                # DefaultMediaCost is owned by TrustedInstaller on Windows 10/11;
                # Wi-Fi succeeds via netsh wlan above, while Ethernet requires Windows Settings.
            }}
            if ($applied) {{ exit 0 }} else {{ exit 1 }}
            "#,
            wlan_block = wlan_block,
            media_val = media_val
        )
    }

    pub fn toggle_metered_connection(enable: bool) -> bool {
        let (_, profile_name, _) = Self::refresh_metered_status_sync();
        let script = Self::build_metered_script(&profile_name, enable);
        let res = run_elevated_powershell(&script);
        let (actual_metered, _, _) = Self::refresh_metered_status_sync();
        res && actual_metered == enable
    }

    pub fn open_network_settings() {
        open_url_or_command("ms-settings:network");
    }

    // -------------------------------------------------------------
    // Step 3: BITS Service (Background Intelligent Transfer Service)
    // -------------------------------------------------------------
    pub fn get_bits_status() -> (bool, String, String) {
        let (is_running, start_type) = query_win_service("BITS");
        let start_type_str = match start_type {
            2 => "Automatic",
            3 => "Manual",
            4 => "Disabled",
            _ => "Unknown",
        };

        let is_restricted = (start_type == 3 || start_type == 4) && !is_running;
        let text = if is_restricted {
            format!("Stopped ({})", start_type_str)
        } else if is_running {
            format!("Running ({})", start_type_str)
        } else {
            format!("Stopped ({})", start_type_str)
        };

        (is_restricted, text, start_type_str.to_lowercase())
    }

    pub fn build_kill_bits_script() -> &'static str {
        r#"
            $ErrorActionPreference = 'SilentlyContinue'
            $svc = Get-Service -Name 'BITS'
            if ($svc -and $svc.Status -ne 'Stopped') {
                Stop-Service -Name 'BITS' -Force
            }
            Set-Service -Name 'BITS' -StartupType Manual
            & "$env:SystemRoot\System32\sc.exe" config BITS start= demand | Out-Null
            $svcAfter = Get-Service -Name 'BITS'
            if ($svcAfter -and $svcAfter.Status -eq 'Stopped' -and ($svcAfter.StartType -eq 'Manual' -or $svcAfter.StartType -eq 'Disabled')) {
                exit 0
            }
            exit 1
        "#
    }

    pub fn kill_and_restrict_bits() -> bool {
        run_elevated_powershell(Self::build_kill_bits_script())
    }

    pub fn open_services_msc() {
        open_url_or_command("services.msc");
    }

    // -------------------------------------------------------------
    // Master Action: Apply All 3 Optimizations in One Single Elevation
    // -------------------------------------------------------------
    pub fn build_apply_all_script(profile_name: &str) -> String {
        let safe_prof = crate::utils::powershell_string(profile_name);
        let has_prof = !profile_name.trim().is_empty() && profile_name != "Active Connection";
        let wlan_block = if has_prof {
            format!(
                r#"
                $prof = {}
                & "$env:SystemRoot\System32\netsh.exe" wlan set profileparameter ('name=' + $prof) cost=Fixed | Out-Null
                if ($LASTEXITCODE -eq 0) {{ $meteredOk = $true }}
                "#,
                safe_prof
            )
        } else {
            String::new()
        };

        format!(
            r#"
            $ErrorActionPreference = 'SilentlyContinue'
            $doOk = $false
            $bitsOk = $false
            $meteredOk = $false

            # 1. Disable Delivery Optimization uploads
            try {{
                New-Item -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization' -Force -ErrorAction Stop | Out-Null
                Set-ItemProperty -Path 'HKLM:\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization' -Name 'DODownloadMode' -Value 0 -Type DWord -Force -ErrorAction Stop
                $doSvc = Get-Service -Name 'DoSvc'
                if ($doSvc -and $doSvc.Status -ne 'Stopped') {{
                    Stop-Service -Name 'DoSvc' -Force
                }}
                Set-Service -Name 'DoSvc' -StartupType Manual
                $doOk = $true
            }} catch {{}}

            # 2. Kill and set BITS to Manual (with valid sc.exe space syntax)
            $bitsSvc = Get-Service -Name 'BITS'
            if ($bitsSvc -and $bitsSvc.Status -ne 'Stopped') {{
                Stop-Service -Name 'BITS' -Force
            }}
            Set-Service -Name 'BITS' -StartupType Manual
            & "$env:SystemRoot\System32\sc.exe" config BITS start= demand | Out-Null
            $bitsAfter = Get-Service -Name 'BITS'
            if ($bitsAfter -and $bitsAfter.Status -eq 'Stopped' -and ($bitsAfter.StartType -eq 'Manual' -or $bitsAfter.StartType -eq 'Disabled')) {{
                $bitsOk = $true
            }}

            # 3. Metered Connection (WLAN profile + DefaultMediaCost if writable)
            {wlan_block}
            try {{
                $path = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\NetworkList\DefaultMediaCost'
                Set-ItemProperty -Path $path -Name 'WiFi' -Value 2 -Type DWord -ErrorAction Stop
                Set-ItemProperty -Path $path -Name 'Ethernet' -Value 2 -Type DWord -ErrorAction Stop
                Set-ItemProperty -Path $path -Name 'Default' -Value 2 -Type DWord -ErrorAction Stop
                $meteredOk = $true
            }} catch {{}}

            if ($doOk -and $bitsOk -and $meteredOk) {{ exit 0 }} else {{ exit 1 }}
            "#,
            wlan_block = wlan_block
        )
    }

    pub fn apply_all_protections() -> bool {
        let (_, profile_name, _) = Self::refresh_metered_status_sync();
        let script = Self::build_apply_all_script(&profile_name);
        let ok = run_elevated_powershell(&script);
        let _ = Self::refresh_metered_status_sync();
        ok
    }
}

fn query_win_service(service_name: &str) -> (bool, u32) {
    let wide_name = to_wide_chars(service_name);
    unsafe {
        let scm = OpenSCManagerW(PCWSTR(ptr::null()), PCWSTR(ptr::null()), SC_MANAGER_CONNECT);
        if scm.is_err() {
            return (false, 0);
        }
        let scm_handle = scm.unwrap();

        let svc = OpenServiceW(
            scm_handle,
            PCWSTR(wide_name.as_ptr()),
            SERVICE_QUERY_STATUS | SERVICE_QUERY_CONFIG,
        );
        if svc.is_err() {
            let _ = CloseServiceHandle(scm_handle);
            return (false, 0);
        }
        let svc_handle = svc.unwrap();

        let mut status = SERVICE_STATUS::default();
        let running = if QueryServiceStatus(svc_handle, &mut status).is_ok() {
            status.dwCurrentState == SERVICE_RUNNING
        } else {
            false
        };

        let mut bytes_needed = 0u32;
        let _ = QueryServiceConfigW(svc_handle, None, 0, &mut bytes_needed);
        let mut start_type = 0u32;

        if bytes_needed > 0 {
            let mut buf = vec![0u8; bytes_needed as usize];
            let config_ptr = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
            if QueryServiceConfigW(
                svc_handle,
                Some(config_ptr),
                bytes_needed,
                &mut bytes_needed,
            )
            .is_ok()
            {
                start_type = (*config_ptr).dwStartType.0;
            }
        }

        let _ = CloseServiceHandle(svc_handle);
        let _ = CloseServiceHandle(scm_handle);

        (running, start_type)
    }
}
