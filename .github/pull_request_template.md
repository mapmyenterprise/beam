## What and why

<!-- What does this change, and why? Link the issue or backlog story (docs/BACKLOG.md). -->

## Checks

<!-- Tick what applies. See CONTRIBUTING.md. -->

- [ ] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass
- [ ] Web changes: `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run test:e2e` pass; I looked at the screenshots
- [ ] Behaviour Archi has is checked against a fixture written by real Archi (or: not needed, because ...)
- [ ] New UI texts go through `t()` and have a German line (`node tools/i18n-check.mjs`)
- [ ] A user-visible change has a line under `[Unreleased]` in `CHANGELOG.md`
- [ ] Backlog, decisions and `knowledge/` updated where they are affected
- [ ] I agree that my contribution is licensed under the MIT licence of this project
