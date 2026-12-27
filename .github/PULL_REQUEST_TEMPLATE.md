## Summary

Describe the user-visible behavior and motivation for this change.

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --locked --all-targets --all-features -- -D warnings`
- [ ] `cargo build --locked`
- [ ] `cargo test --locked`
- [ ] Tested in a Windows desktop session (if UI, tray, taskbar pill, or firewall behavior changed)

## Checklist

- [ ] Commits follow Conventional Commits format
- [ ] Regression tests added for bug fixes (using isolated test data and mocks, never modifying live system state)
- [ ] Documentation updated (`README.md`, `CHANGELOG.md`, or `CONTRIBUTING.md`) where needed
