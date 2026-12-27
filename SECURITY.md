# Security Policy

## Supported Versions

Only the latest minor release receives security fixes.

| Version | Supported |
| --- | --- |
| 1.1.x | Yes |
| < 1.1.0 | No |

## Security Model

BandPill is designed to run locally on Windows with minimal privileges:

- **Local-only operation:** BandPill does not send telemetry, crash reports, or usage statistics to any external server. Settings and usage history stay in `%LOCALAPPDATA%\BandPill`.
- **Privilege separation:** Daily bandwidth tracking and the dashboard run under a standard Windows user account. Administrator privileges (UAC) are requested only when creating or removing Windows Firewall rules, stopping BITS, or changing Delivery Optimization and metered connection settings.
- **Scoped process and firewall actions:** Process termination verifies the executable path on the opened process handle before terminating. Firewall blocks target exact executable paths, roll back partial failures, and retain pending Auto-Cut restores across unexpected exits.
- **Restricted loopback IPC:** The local loopback listener accepts only single-instance activation commands to focus the existing dashboard window.

## Verifying Releases

Every GitHub Release is built from this repository by [.github/workflows/release.yml](.github/workflows/release.yml) and includes a SHA-256 checksum file:

```powershell
Get-FileHash .\BandPill-v1.1.0-windows-x86_64.zip -Algorithm SHA256
```

Releases published after `v1.1.0` also include signed GitHub Artifact Attestations covering both `BandPill.exe` and the release ZIP archive:

```powershell
gh attestation verify .\BandPill-v1.1.0-windows-x86_64.zip -R belbakhoucheakramkhaled/BandPill
gh attestation verify .\BandPill.exe -R belbakhoucheakramkhaled/BandPill
```

## Reporting a Vulnerability

Please do not open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately through [GitHub Security Advisories](https://github.com/belbakhoucheakramkhaled/BandPill/security/advisories/new).

Include as much detail as possible:

- BandPill version and Windows version (Windows 10 or 11, build number)
- Whether BandPill was running as a standard user or administrator
- Clear reproduction steps or proof of concept
- Potential impact and any suggested mitigation

You can expect an initial acknowledgment within 7 days and coordinated disclosure once a fix is verified and released.
