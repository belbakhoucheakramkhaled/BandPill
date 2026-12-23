# BandPill

BandPill shows today's data usage on the Windows taskbar. Open the counter or the tray icon to see download and upload speeds, find which apps are active, and manage background transfers.

## Install or update

1. Download the Windows x64 ZIP from the [latest release](https://github.com/belbakhoucheakramkhaled/BandPill/releases/latest).
2. If BandPill is running, choose **Quit BandPill** from the tray menu. Closing the dashboard keeps the tracker running.
3. Extract the ZIP and open `BandPill.exe`. The dashboard needs the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

Use Windows 10 or 11 on x64. Tracking works with a standard Windows account. Some Data Saver actions request administrator privileges. If you move the executable after enabling startup, turn **Start BandPill when I sign in** off and back on to update the path.

## Track data use

- **Overview** shows today's totals and the last minute of traffic. Hover over the chart for a reading. Use **Ctrl+F** to find an app, then sort by name, speed or daily usage.
- **Settings** controls the taskbar counter, units, download alerts, network adapters and startup. Drag the taskbar counter to reposition it or lock its position from the context menu.
- **About** shows the version, access level, active network and local data folder.

Daily totals come from Windows network adapter counters while BandPill is running. Physical adapter mode excludes virtual interfaces. All adapters mode also includes eligible virtual interfaces and skips recognized VPN overlays when a physical adapter is up.

Per-app usage and download alerts are estimates. BandPill uses process I/O for apps with network connections and scales it against measured adapter traffic. Local disk activity can affect attribution, and short connections can be missed.

## Manage network access

Open an app's action menu in **Overview** to cut or restore its network access. A manual cut creates Windows Firewall rules that remain until you restore access. **End task** closes a process. **Stop and block** also closes it again if it restarts while BandPill is running. Save your work first. Protected processes have limited actions.

### Inactive apps

1. Open **Data Saver** and find **Inactive apps**.
2. Use **Running** to choose apps, including those with no current network traffic. Press **Ctrl+F** to search by name or executable.
3. Set the delay and enable **Auto-Cut** as administrator. BandPill pauses network access after the app stays in the background for that long. Switching back restores access.
4. Use **Selected** to review or remove saved choices, including apps that have closed.

New installations start with no apps selected. Auto-Cut uses Windows Firewall. Quit BandPill normally to restore automatic cuts. If it closes unexpectedly, start it as administrator to retry pending restores.

### Windows background transfers

**Data Saver** can disable Delivery Optimization peer uploads, change the metered connection setting and stop Background Intelligent Transfer Service (BITS) transfers. **Apply all protections** requests all three changes. These settings can affect updates and other apps and can persist after BandPill exits. Use the shortcuts beside each setting to review or change it in Windows.

## Local data

BandPill saves settings and usage in `%LOCALAPPDATA%\BandPill`. Existing installations may use `%LOCALAPPDATA%\DataUsageTracker`. The tracker saves counters about every ten seconds, resets at local midnight and keeps up to 30 daily history entries. **Reset today** clears the current day's totals and per-app usage.

The dashboard runs locally with HTML, CSS and JavaScript embedded in the executable. Rust handles tracking, native Windows controls and the WebView2 host. A local loopback listener lets a second launch open the existing dashboard.

## Build from source

Install stable Rust for Windows MSVC and Visual Studio C++ Build Tools with the Windows SDK.

```powershell
git clone https://github.com/belbakhoucheakramkhaled/BandPill.git
cd BandPill
cargo build --release --locked
```

The executable is in `target\release\BandPill.exe`. See [Contributing](CONTRIBUTING.md) for tests and development instructions.

## License

BandPill uses the [MIT License](LICENSE).
