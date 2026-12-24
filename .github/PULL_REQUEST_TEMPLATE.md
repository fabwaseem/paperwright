## What changes, and why

## How it was checked

<!-- Name the system you tried it on. "Not tried on macOS" is a fine answer. -->

- [ ] `pnpm headers`, `pnpm lint`, `pnpm typecheck` and `pnpm test` pass
- [ ] `cargo clippy --all-targets -- -D warnings` and `cargo test` pass in `src-tauri`
- [ ] A change to redaction has a test that tries to find the removed text again
- [ ] Samples and pictures contain only invented data
- [ ] `CHANGELOG.md` says what a user will notice, if anything
- [ ] After a dependency change: `pnpm notices`
