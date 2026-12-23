## BandPill 1.1.0

This release adds a Windows-style dashboard with a live traffic chart, searchable application lists and controls for background network use.

### What changed

- Search running apps by name or executable under **Data Saver**. The **Selected** view keeps saved choices available after an app closes.
- Set how long an app can stay in the background before Auto-Cut pauses its connection. Switching back restores access. Auto-Cut requires administrator privileges.
- Review download alerts and manage network access from the dashboard, taskbar counter or tray.
- Improve adapter filtering, preserve daily totals across restarts and verify process identities before ending tasks.
- Keep failed firewall restores available for retry and restrict local activation commands to opening the dashboard.

### Install or update

Download the Windows x64 ZIP, quit any running copy of BandPill, extract the archive and open `BandPill.exe`. The dashboard requires Microsoft Edge WebView2 Runtime. Existing settings and usage data are preserved.

The ZIP includes the executable, README and MIT license. To verify the download, compare the output of the following command with the accompanying SHA-256 file.

```powershell
Get-FileHash .\BandPill-v1.1.0-windows-x86_64.zip -Algorithm SHA256
```
