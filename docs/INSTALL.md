# Install

Supported: **Linux x86_64**, **Windows x64** and **macOS 12+ (Apple
Silicon)**. Intel Macs and universal binaries are out of scope for v1.
Alpha version: `0.1.0-alpha.7` (`v0.1.0-alpha.7` tag).

## Linux and FastEmbed

The static Linux x86_64 binary in alpha.7 can crash while loading
ONNX Runtime for local embedding or reranking.
BM25 search with all hybrid stages disabled does not load ONNX Runtime.

For local models, use [Option B](#option-b--cargo) with the default dynamic
linking on Linux. If you already have a release binary on your `PATH`,
run `command -v docsbase` before `docsbase install`. Make sure it points
to Cargo's copy (usually `~/.cargo/bin/docsbase`) so the CLI registers
the same build for the daemon. Use that copy for subsequent commands too.
Installing a release with `docsbase update` can restore the static binary.

## Option A — script (recommended)

Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/punkhomov/docsbase-memory-mcp/main/install.sh | DOCSBASE_CHANNEL=prerelease sh
```

Windows (PowerShell):

```powershell
$env:DOCSBASE_CHANNEL = "prerelease"
irm https://raw.githubusercontent.com/punkhomov/docsbase-memory-mcp/main/install.ps1 | iex
```

macOS (Apple Silicon; same `install.sh`, stock `curl`/`tar`/`shasum`):

```sh
curl -fsSL https://raw.githubusercontent.com/punkhomov/docsbase-memory-mcp/main/install.sh | DOCSBASE_CHANNEL=prerelease sh
```

What the script does:

1. Resolves the version (`DOCSBASE_VERSION` env or latest GitHub Release).
2. Downloads the asset for your OS/arch
   (`docsbase-<version>-linux-x86_64.tar.gz` / `docsbase-<version>-windows-x86_64.zip` /
   `docsbase-<version>-macos-aarch64.tar.gz`).
3. Verifies `sha256sum` against the published `.sha256` file. This is an
   integrity check (truncated/corrupt download); the checksum ships in the
   same release as the asset, so it is not a security boundary. For
   authenticity, releases carry SLSA provenance — verify it manually with
   `gh attestation verify` (below).
4. Installs the binary into `~/.local/bin` (`%USERPROFILE%\.local\bin` on
   Windows, added to `PATH` for the current user) and runs `docsbase install`.

Channels and pinning:

The scripts install the latest **stable** release by default. While the
project publishes only prereleases (all `0.x` tags today), the stable channel
has nothing to resolve; opt in to the prerelease channel explicitly:

```sh
DOCSBASE_CHANNEL=prerelease sh install.sh
```

```powershell
$env:DOCSBASE_CHANNEL = "prerelease"; iex (irm .../install.ps1)
```

`DOCSBASE_VERSION` pins an exact tag and overrides the channel:

```sh
DOCSBASE_VERSION=v0.1.0-alpha.7 sh install.sh
```

```powershell
$env:DOCSBASE_VERSION = "v0.1.0-alpha.7"; iex (irm .../install.ps1)
```

## Option B — Cargo

```sh
git clone https://github.com/punkhomov/docsbase-memory-mcp.git
cd docsbase-memory-mcp
corepack enable
corepack install
pnpm install --frozen-lockfile
pnpm --dir web build
cargo install --path . --locked --features cli-full
docsbase install
```

Requires Rust 1.100.0+ and the exact Node.js version in `.node-version`.
Corepack uses the pnpm version and checksum pinned in the root `package.json`.
Local dev uses the stable 1.100.0 pinned in
`rust-toolchain.toml`; MSRV builds use `--locked`.

## Option C — manual

1. Download the asset + `.sha256` from
   [Releases](https://github.com/punkhomov/docsbase-memory-mcp/releases).
2. Verify: `sha256sum -c docsbase-*.sha256` (Linux),
   `shasum -a 256 -c docsbase-*.sha256` (macOS), or `Get-FileHash` against
   the `.sha256` content (Windows).
3. Verify provenance (recommended):
   `gh attestation verify <asset> --repo punkhomov/docsbase-memory-mcp`.
4. Put the binary on `PATH` and run `docsbase install`.

## What `docsbase install` does

- Stops the daemon, waits for the admission lease, clears stale state.
- Atomically copies the current executable to the data dir
  (`~/.local/share/docsbase-memory-mcp/bin/docsbase` on Linux,
  `~/Library/Application Support/docsbase-memory-mcp/bin/docsbase` on macOS,
  `%LOCALAPPDATA%\docsbase-memory-mcp\bin\docsbase.exe` on Windows).
- Writes the owned manifest `install.json` (binary, socket/pipe, cache root,
  `build_id`, protocol/schema versions). `build_id` always describes the file
  that was installed, never the process that ran the command: `update` records
  the released version, `update --from <path>` asks that binary for its
  `--version` (and records `docsbase unknown` when it cannot answer).
- Prints the installed path and manifest location.

Custom locations (used by tests and advanced setups):

```sh
DOCSBASE_CACHE_DIR=/tmp/dbc-cache \
DOCSBASE_DATA_DIR=/tmp/dbc-data \
DOCSBASE_CONFIG_DIR=/tmp/dbc-config \
docsbase install
```

## Updating

```sh
docsbase update              # latest release; no-op when already current
docsbase update --check      # only report whether an update exists
docsbase update --force      # reinstall the current version
docsbase update --version v0.1.0-alpha.7   # pin a release tag
```

`docsbase update` downloads the release asset for your platform, verifies
sha256 (integrity), then replaces both the owned copy (data dir) and the
binary that invoked the command. It reuses the same daemon coordination as
`docsbase install`: the daemon is stopped, the admission lease is taken, and
the binary is swapped atomically; the daemon restarts on next use.

Requirements: `curl`, `sha256sum` and `tar` on Linux; `curl`, `tar` and
`shasum` on macOS (all stock); PowerShell on Windows.
`--from <PATH>` installs a local binary instead, skipping download and
verification (used by tests and air-gapped setups).

Environment:

- `DOCSBASE_REPO=owner/name` — use a fork's releases.

## Upgrading the index

Builds with Tantivy 0.27 use tokenizer version 8. Some English word stems
changed. For example, `adding` now matches `add`. Search refuses an index
built by version 7, including indexes created by alpha.7.

After installing the new CLI and daemon, run `docsbase index /path/to/project`
once per project. Keep your existing cache. This applies to both legacy
registries and v2 catalogs. For a Website deployment, stop the service,
index the project, then restart `docsbase serve --project /path/to/project`.

## Uninstall

```sh
docsbase uninstall        # dry-run: lists owned artifacts + indexed projects
docsbase uninstall --yes  # deletes the binary, launcher, manifest and cache root
```

Only paths recorded in the owned manifest (plus the wholly owned cache root)
are ever deleted. Config files are kept.

## Troubleshooting

- `daemon did not release the admission lease`: a blocking job is winding
  down — wait and retry; `docsbase daemon stop` first.
- `manifest … is not the configured cache`: the manifest was tampered with
  or copied from another machine — reinstall from the real binary.
- Windows: if `docsbase` is not found after install, reopen the terminal
  (installer updates the user `PATH`).
- macOS: the binary is ad-hoc signed (Apple Silicon requires a valid
  signature) and `curl` installs are not quarantined, so no Gatekeeper prompt
  is expected; a browser-downloaded archive may be quarantined — prefer
  `install.sh` or run `xattr -d com.apple.quarantine docsbase`.


## Full CLI distribution (2026-11-08)

Official release builds use `cli-full`, which includes `hybrid-local` and
`hybrid-remote`. Models and ONNX Runtime remain separate explicit provisioning.
For a full source build use `cargo build --release --locked --features cli-full`
after building the Web assets. The Linux packaging command
`cargo release-static --locked` has the [FastEmbed limitation](#linux-and-fastembed).
A plain Cargo build retains the lean dependency set.

Upgrade alpha.5 to use the bundled providers and Web panel.


## Local Web panel

See [WEB.md](WEB.md) for `docsbase web --open`, session security, Web settings,
source-build frontend preparation and diagnostics. Official cli-full includes
Web; Cargo default stays lean.
