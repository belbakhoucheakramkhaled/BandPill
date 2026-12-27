<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/logo-light.svg">
    <img src="docs/logo-light.svg" alt="BandPill" width="248">
  </picture>
</p>

<h1 align="center">BandPill</h1>

<p align="center">
  <strong>Bandwidth monitor and Data Saver for Windows.<br>Live taskbar counter, per-app firewall controls, and background traffic blocking.</strong>
</p>

<p align="center">
  <a href="https://github.com/belbakhoucheakramkhaled/BandPill/releases/latest"><img src="https://img.shields.io/github/v/release/belbakhoucheakramkhaled/BandPill?label=release&style=flat-square&color=0067b1&labelColor=4b5563" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-18181b?style=flat-square&labelColor=4b5563" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/rust-1.1%20MB%20binary-18181b?style=flat-square&labelColor=4b5563" alt="1.1 MB native Rust binary">
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20x64-18181b?style=flat-square&labelColor=4b5563" alt="Windows 10 and 11 x64">
  <br>
  <img src="https://img.shields.io/badge/ui-WebView2%20%2B%20Direct2D-18181b?style=flat-square&labelColor=4b5563" alt="WebView2 and Direct2D UI">
</p>

<p align="center">
  <img src="docs/hero.png" alt="BandPill dashboard and Windows taskbar counter" width="100%">
</p>

<p align="center">
  <a href="https://github.com/belbakhoucheakramkhaled/BandPill/releases/latest"><strong>Download Latest Release (Windows x64)</strong></a>
  &middot;
  <a href="#why-bandpill">Why BandPill</a>
  &middot;
  <a href="#install-or-update">Install</a>
  &middot;
  <a href="#security-and-smartscreen">Security &amp; Verification</a>
  &middot;
  <a href="CHANGELOG.md">Changelog</a>
</p>

BandPill shows today's data usage on the Windows taskbar. Open the counter or the tray icon to see download and upload speeds, find which apps are active, and manage background transfers.

## Why BandPill

Windows updates, peer delivery, and idle desktop apps can quickly burn through metered Wi-Fi, mobile hotspots, or limited monthly plans. BandPill focuses on immediate visibility and one-click control without background bloat, accounts, or paywalls.

| Capability | BandPill | Windows Data Usage | GlassWire | NetLimiter |
| --- | --- | --- | --- | --- |
| Price and license | Free (MIT, open source) | Built-in | Freemium / Paid | Paid |
| Always-visible taskbar counter | Yes (floating pill) | No | No (separate mini graph) | Optional taskbar bar |
| Per-app firewall cut | Yes | No | Paid tier | Yes |
| Auto-Cut inactive apps | Yes (background timer) | No | No | No |
| Windows background drain controls | Yes (DO, Metered, BITS) | Manual Windows settings | No | Manual rules |
| Telemetry or account required | None (local only) | Windows OS | Account / cloud options | License key |

## Install or update

1. Download the Windows x64 ZIP from the [latest release](https://github.com/belbakhoucheakramkhaled/BandPill/releases/latest).
2. If BandPill is running, choose **Quit BandPill** from the tray menu. Closing the dashboard keeps the tracker running.
3. Extract the ZIP and open `BandPill.exe`. The dashboard needs the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

Or install directly with [Scoop](https://scoop.sh/):

```powershell
scoop install https://raw.githubusercontent.com/belbakhoucheakramkhaled/BandPill/master/packaging/scoop/bandpill.json
```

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

## Security and SmartScreen

Because `BandPill.exe` is currently an unsigned open-source binary (no paid commercial code-signing certificate yet), Windows Defender SmartScreen may display a "Windows protected your PC" prompt on first launch. To continue after verifying the download, choose **More info** and then **Run anyway**.

You can verify every release before running it:

1. **Check the SHA-256 hash** against the `.sha256` file attached to the release:

```powershell
Get-FileHash .\BandPill-v1.1.0-windows-x86_64.zip -Algorithm SHA256
```

2. **Inspect the public build pipeline** in [.github/workflows/release.yml](.github/workflows/release.yml). Releases built after `v1.1.0` also publish signed GitHub build provenance attestations that can be verified with the GitHub CLI:

```powershell
gh attestation verify .\BandPill-v1.1.0-windows-x86_64.zip -R belbakhoucheakramkhaled/BandPill
```

3. **Build from source** locally using the instructions below.

BandPill stores all settings and counters locally, makes no telemetry requests, and only asks for administrator privileges when you modify Windows Firewall rules or Windows Data Saver settings. See [SECURITY.md](SECURITY.md) for the full security model and vulnerability reporting instructions.

## Build from source

Install stable Rust for Windows MSVC and Visual Studio C++ Build Tools with the Windows SDK.

```powershell
git clone https://github.com/belbakhoucheakramkhaled/BandPill.git
cd BandPill
cargo build --release --locked
```

The executable is in `target\release\BandPill.exe`. See [Contributing](CONTRIBUTING.md) for tests and development instructions, [Changelog](CHANGELOG.md) for release history, and [packaging/winget/README.md](packaging/winget/README.md) for Winget packaging manifests.

## License

BandPill uses the [MIT License](LICENSE).
