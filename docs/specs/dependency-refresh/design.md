# Dependency refresh design

## 2026-12-20 · DEP1

Use targeted Cargo updates. A fresh resolution cannot satisfy the Serde
minimum while 1.0.229 is yanked and 1.0.230 is still in quarantine. Existing
locked entries remain subject to the independent age and checksum audit.

| Dependency | Rationale |
| --- | --- |
| notify 8.2.2 | Prevent a queued Windows callback from restarting a watch during shutdown. The IPC timeouts in #222 still need investigation. |
| pin-project-lite 0.2.19 | Replace the yanked version and pick up stricter checks on generated drop implementations. |
| zstd 0.13.6, zstd-safe 7.4.2, url 2.5.9, pulldown-cmark 0.13.6 | Pick up fixes for context reuse, buffer handling, URL recursion and wikilink parsing. Production Markdown parsing leaves wikilinks disabled. |
| rustls 0.23.48, toml 1.2.3, ignore 0.4.35, anyhow 1.0.105, blake3 1.8.9 | Maintain the existing TLS, configuration, traversal, error and hashing dependencies within their declared ranges. |

Cargo selects existing windows-sys 0.59 and getrandom 0.3 releases for
some transitive consumers. The direct Windows API dependency stays at 0.61.2.
BLAKE3 uses constant_time_eq 0.6.2 while zip keeps 0.4.2.

Keep SQLite upgrades separate. SQLite 3.54.1 opens an immutable database
with a read-only descriptor. The registry inspector relies on an exclusive
native lock on the same file. A Linux comparison with 3.53.2 reproduced
the lock failure on 3.54.1. Preserve the inspection contract during migration.
