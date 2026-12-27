# Changelog

All notable changes to BandPill are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Build provenance attestation step in the Windows release workflow.
- Winget package manifests under `packaging/winget/` for `AkramBel.BandPill`.
- Project health files (`SECURITY.md`, `CHANGELOG.md`, GitHub issue forms, and pull request template).
- GitHub social preview asset and GitHub Pages landing page under `docs/`.

### Changed
- Expanded `README.md` with a feature comparison table, top download links, and SmartScreen verification instructions.

## [1.1.0] - 2026-12-23

### Added
- Windows 11-style WebView2 dashboard with light and dark themes, live 60-second traffic graph, hover inspection, and searchable/sortable application table.
- Live running-app discovery and instant search under **Data Saver -> Inactive apps**, with **Running** and **Selected** tabs and persistence for closed apps.
- Theme-aware SVG logo lockups and README hero banner.
- Automated Windows CI checks (`cargo fmt`, `cargo clippy`, `cargo test`) and versioned GitHub Release workflow with SHA-256 checksums.

### Changed
- Grouped tray and taskbar quick actions and refined native download alerts and permission prompts.
- Replaced daily rollover date handling with Windows local time APIs.
- Updated repository metadata and dependencies to resolve RustSec advisories and withdrawn crates.

### Fixed
- Verified process executable identity on the same Windows handle before ending tasks and targeted exact executable paths for manual network cuts.
- Verified Windows Firewall rule changes, rolled back partial blocks, and retained pending Auto-Cut restores across shutdowns.
- Restricted local loopback IPC commands strictly to opening the dashboard.

## [1.0.0] - 2026-11-08

### Added
- Initial Windows bandwidth monitor with a floating Direct2D taskbar pill counter and system tray integration.
- Per-app usage estimation, download alerts, and Windows Data Saver controls (Delivery Optimization, Metered connection, BITS, and Auto-Cut).

[Unreleased]: https://github.com/belbakhoucheakramkhaled/BandPill/compare/v1.1.0...HEAD
[1.1.0]: https://github.com/belbakhoucheakramkhaled/BandPill/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/belbakhoucheakramkhaled/BandPill/releases/tag/v1.0.0
