# Dependency refresh

## 2026-12-20 · DEP1

- FR-1. Update compatible Rust dependencies without changing the manifest,
  toolchain, feature selection, vendored sources or search baseline. Keep
  the existing SQLite and Serde pins for this batch.
- FR-2. Keep the default dependency graph offline and retain the
  [14-day publication policy](../../supply-chain.md).
- SC-1. Check the lock against the registry and the reviewed vendor trees.
  Exercise configuration, file watching, search quality and offline behavior.
  Require formatting, strict Clippy and the four required PR checks.
