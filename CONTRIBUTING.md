# Contributing to BandPill

## Development setup

Use Windows 10 or 11, the stable Rust MSVC toolchain, Visual Studio C++ Build Tools with a Windows SDK, and the Microsoft Edge WebView2 Runtime.

```powershell
git clone https://github.com/belbakhoucheakramkhaled/BandPill.git
cd BandPill
cargo build --locked
cargo run --locked --bin BandPill
```

Quit an existing BandPill instance before running a development build. A second launch normally opens the existing dashboard.

## Project structure

- `src/main.rs` owns the Windows message loop, background operations and dashboard actions.
- `src/net/` reads adapter counters, process information and network connections.
- `src/tracker.rs` calculates usage, plans Auto-Cut actions and manages alerts.
- `src/config.rs` and `src/storage.rs` handle local settings, daily counters and history.
- `src/datasaver.rs` manages Windows transfer settings.
- `src/ipc.rs` handles single-instance startup and dashboard activation.
- `src/ui/` contains the native Windows controls and the WebView2 host.
- `ui/` contains the dashboard HTML, CSS and JavaScript. Rebuild the Rust application after editing these files.
- `tests/` contains integration tests. Unit tests live alongside the Rust modules.

## Checks

Run the same checks as the Windows build before submitting changes.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo build --locked
cargo test --locked
```

Run the embedded dashboard test in a desktop session with WebView2 installed.

```powershell
cargo test --locked --lib dashboard_webview_round_trip -- --ignored
```

Keep test data in an isolated directory. Use synthetic process names and mock Windows system changes. Test elevated operations in a disposable Windows environment.

## Pull requests

Create a feature branch from `master`. Separate unrelated changes into Conventional Commits. Include regression tests for bug fixes and describe the user-visible behavior and verification steps in the pull request.

## License

Contributions are licensed under the [MIT License](LICENSE).
