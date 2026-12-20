# SPECIFICATION: hybrid-local (итерация 4)

**Status:** Draft, ревизия 0.8 · **Дата:** 2026-10-23
**Constitution:** `docs/specs/constitution.md` (1.3.0)
**Related:** `docs/specs/hybrid-providers/` (dense/RRF), `docs/specs/ann-index/` (ANN),
ADR-12 (cache key), ADR-13 (local models behind a flag), ADR-14 (OpenRouter),
ADR-17 (this iteration).

**Delta 0.3 (2026-10-23, web verification):**
- **ORT matrix is 5, not 6.** ONNX Runtime 1.24.4 ships `linux-x64`, `linux-aarch64`,
  `osx-arm64`, `win-x64`, `win-arm64`; **macOS x86_64 was dropped** and minimum macOS is
  **14.0**. `ort v2.0.0+` maps to ORT **1.24.4** (`api-24`), so pin `1.24.4`, not a range.
- **Model sizes are decisive.** `bge-small-en-v1.5` onnx 133 MB (MIT, 384/Cls);
  `multilingual-e5-small` fp32 470 MB / int8 118 MB (MIT, 384/Mean);
  `bge-reranker-base` **1.11 GB** (MIT); `jina-reranker-v1-turbo-en` int8 **38 MB**
  (Apache-2.0, 37.8M params, 8K tokens). The registry lists jina v1 turbo int8 as the
  supported reranker (bge remains an option); **nothing is selected by default** — the
  reranker is chosen with `models use rerank <name>` exactly like
  the embedder. `jina-reranker-v2` stays excluded (CC-BY-NC-4.0, verified).
- **Role-aware prefixes are mandatory.** E5 requires `query: ` / `passage: ` prefixes;
  BGE v1.5 requires the query instruction `Represent this sentence for searching relevant
  passages: ` on queries only. Embedding a query without its prefix silently degrades
  retrieval. The `Embedder` trait gains `embed_query` (default = `embed`); the registry
  carries `query_prefix`/`passage_prefix` and `prompt_version`, and `model_id` includes
  `@p<version>` so a prefix change invalidates vectors.
- **fastembed 7.1.1 loads embedding ONNX via `Vec<u8>`** (no file-based source). This is not
  temporary: 7.5.0 still has `onnx_file: Vec<u8>` (only rerank has `OnnxSource`), and 7.5.0
  pins `ort = 2.0.0-rc.15`, whose MSRV is 1.92. With the chosen int8 models (118 MB, 38 MB)
  the extra copy is bounded; the budget is RSS, not disk. Revisit only with an MSRV bump.

**Delta 0.4 (2026-10-23, independent spec review):** five blockers fixed before T1:
`fastembed` must be `default-features = false` with a direct `ort` `load-dynamic`
dependency (otherwise the build links/downloads ORT and pulls hf-hub/image/native-tls);
the "7.5 adds file-based embedding loading" claim was false (7.5 still uses `Vec<u8>`,
`OnnxSource` is rerank-only, and 7.5 pins ort rc.15, whose MSRV is 1.92); `models use` must work in
a `hybrid-local`-only build (per-provider probe); `embed_query` needs the
`daemon::tools::dense_candidates` call site; and one canonical `embedding_model_id` must
replace the `cache_model_id`/`Embedder::model_id` split. Also: structural
`ProjectFileConfig` (no `[providers]` in projects), provider-entry-aware runtime
resolution and `init_from` ordering, purpose-first `models use embed|rerank`,
non-openrouter `model` required (OpenRouter defaults unchanged), exact cooldown pins,
platform CI coverage, and a new lifecycle requirement (remove/uninstall/re-pin/
observability). FR-14 was renumbered to FR-13.

**Delta 0.5 (2026-10-23, second independent spec review — muse):** five blockers and five
majors fixed before T1. (1) P4's `model_id` now includes `@p<prompt_version>`, matching
FR-9. (2) FR-5/T3 resolve `model`/`dimensions` per provider — OpenRouter keeps its defaults,
fastembed requires `model` and derives/validates dims, so "missing model" is representable
and is `Admission` rather than silently inheriting the OpenRouter default. (3) FR-1 is
scoped to the project file: only the global `[providers.fastembed].runtime_path` participates
in FR-11. (4) Fetch failures (offline/transport, hash/size, corrupted cache) are `Admission`
with one action; only post-load inference/session failures are `Internal`. (5) Task order is
T1→T3→T2 (T2 consumes the T3 schema), and CLI wiring for `connect`, `models fetch/list` and
`models remove` is owned explicitly. Majors: T3 now includes `hybrid/openrouter.rs` and pins
the legacy OpenRouter key byte-for-byte; one model instance per cache key (model id +
`max_length` + `intra_threads` + runtime path); `connect openrouter` probes `GET /key`
(0 tokens) and `models use` probes one embed + one rerank with a fake `Transport`; numeric
size caps (2 GiB/file, 3 GiB total, 256 MiB archive, 512 MiB extracted) and a
1.5x + 256 MiB free-space preflight; `models remove` uses a shared/exclusive `.lock` and
`--force` semantics. Minors: exact pins for `flate2`/`tar`/`zip`, stale Delta 0.3 CLI line,
registry file set instead of a fixed count, extra `connect` RED tests, and the
`ProviderState`/`RuntimeStatus` mapping plus the corrected `intra_threads` note.

**Delta 0.6 (2026-10-23, delta review of rev 0.5):** verdict READY; all 15 prior findings
confirmed fixed. Three new P1s and four P2s fixed in the delta: (1) feature matrix is
explicit — `connect openrouter` compiles under `hybrid-remote`, `connect fastembed`/status
and `models fetch/list/remove` under `hybrid-local`, both may coexist; T2 verifies a
local-only build separately. (2) `embedding_model_id`'s fastembed arm MUST call
`models::canonical_id`, so T1 and T3 cannot grow two formatters; cross-test every registry
entry. (3) the loaded embedder/reranker holds the shared `.lock` guard for its lifetime
(T4/T5), so `models remove` can actually refuse; T9 depends on T4/T5. P2s: §6.4 no longer
says bare `OnceLock`; the probe is a dedicated single-shot path (no retry wrapper;
401/403 → Admission check-key, transport → Admission retry); the CLI table now lists
`fetch --force`/`remove --force`; "expected bytes" is defined (Σ `files[].size` for fetch,
archive + extracted library for connect); `files[]` is the authoritative registry file set;
`models use` requires `--dims` for OpenRouter rather than silently defaulting it.

**Delta 0.7 (2026-10-23, full review with Mercury 3):** verdict NEEDS-REVISION; two majors
and six minors fixed. (M1) `connect` preflight now has a real operand: the five-target
table carries `archive_size` and `library_size`, expected = their sum, and filling the table
from the official Microsoft release is the OQ-1 T2 deliverable. (M2) macOS runtime install
now strips `com.apple.quarantine` if present, verifies `codesign --verify --strict`, and
ad-hoc signs only on failure; T2 tests the command sequence, T8 checks it live. Minors:
`uninstall` scope aligned with T9 (runtime + model caches); `--path` defined (project root
override, error with `--global`); T2's stale `models::fetch` Consumes clause removed; the
per-platform extracted library file is named (`.so`/`.dylib`/`onnxruntime.dll`); the four
fastembed tokenizer files are a registry invariant; OQ-1 is explicitly a T2 deliverable;
`models use` is included in the feature matrix; a verified `.complete` fetch is a no-op and
does not take the exclusive lock; SC-5 asserts provider-specific probe gating.

**Delta 0.8 (2026-10-23, muse delta review of rev 0.7):** NEEDS-REVISION; all Mercury
findings confirmed FIXED, one new major + five minors fixed. (Major) a verified complete
`fetch` now takes the **shared** `.lock` for verify-and-return (never the exclusive lock),
so it serializes with `remove`/`--force`; test renamed `fetch_complete_takes_shared_lock`.
Minors: product-design feature list now includes `models use`; tokenizer rows require **at
least** the four files (presence test, not a count) so BYO rows may add files; FR-13's
parenthetical distinguishes the five-target connect sizes from registry fetch sizes; T6
verifies both `hybrid-local` and `hybrid-local,hybrid-remote` so the OpenRouter probe arm
compiles; T8 records the macOS signature state and confirms `init_from` on a real macOS
run.

## 1. Problem

Hybrid retrieval supports one provider, OpenRouter (`hybrid-remote`), which needs an API
key and network access on index/backfill/search. Projects with privacy requirements or
without network cannot use dense retrieval or rerank at all, and there is no way to run the
whole hybrid pipeline offline. The build already has an extension point (`Embedder`,
`Reranker`) but no local implementation, no runtime/model lifecycle, and no configuration
model for "this machine has provider X".

## 2. Goals / Non-goals

Goals:
- **G1.** A local `fastembed` provider for embedding and rerank behind feature
  `hybrid-local`; existing `Embedder`/`Reranker` contracts unchanged.
- **G2.** The default build stays fully offline (no `fastembed`, `ort`, `tokenizers`,
  `hf-hub`, `ureq`, `reqwest` in `cargo tree`).
- **G3.** No network on index/search paths: runtime and models are prepared only by explicit
  `docsbase connect` / `docsbase models fetch`.
- **G4.** One configuration model for providers and models: `[providers.*]` is machine-local
  (global config only); model selection is project-local by default, or global defaults for
  new projects.
- **G5.** Reproducibility: pinned model revisions, sha256 for runtime and model files,
  atomic/idempotent installation.

Non-goals:
- GPU/CUDA/Metal/DirectML, image models, fine-tuning, model auto-update.
- MCP tools for connect/fetch (CLI only).
- Default models or any automatic download.
- Changes to `search_docs`, MCP schemas, ANN contracts, or ranking.

## 3. Users / Actors

- **Developer (local machine)** — wants semantic search offline, runs `connect` and
  `models fetch` once, then edits project config.
- **Operator/CI** — prepares a machine reproducibly (`connect --check`, `models fetch`),
  must be able to run without interactive prompts.
- **Coding agent (MCP client)** — consumes `search_docs`; never triggers downloads and must
  get an actionable error if the provider is not prepared.
- **Maintainer** — needs a dependency/artifact story that does not grow the default build.

## 4. Prioritized user stories

### P1 — Prepare the local provider on this machine
As a developer, I want `docsbase connect fastembed` to install the ONNX Runtime and
register the provider, so that local models can run without a preinstalled runtime.

**Why this priority:** nothing else works without the runtime; it is the setup gate.
**Independent test:** on a clean data dir, `connect fastembed` writes
`[providers.fastembed]` to the global config and the runtime file exists; a second run
changes nothing.
**Acceptance scenarios:**
- Given no runtime and network access, when `connect fastembed` runs, then the pinned
  runtime is downloaded, its sha256 matches, and the provider is `Connected`.
- Given an already installed runtime, when `connect fastembed` runs again, then it is a
  no-op (no download).
- Given a corrupted download, when sha256 does not match, then nothing is installed and the
  command fails with an actionable error.

### P2 — Fetch a model explicitly
As a developer, I want `docsbase models fetch bge-small-en-v1.5` to download a pinned model,
so that later searches are offline and reproducible.

**Why this priority:** separates the only network step from search, and keeps the build and
runtime free of weights.
**Independent test:** after `fetch`, the model directory has every registry file and a
`.complete` marker; repeating `fetch` downloads nothing.
**Acceptance scenarios:**
- Given network access, when `fetch <name>` runs, then all pinned files are downloaded,
  size/sha256 verified, and the cache is marked complete.
- Given no network, when `fetch <name>` runs and the model is absent, then it fails with an
  error that names the missing model and does not leave a partial install.
- Given a partially downloaded model, when search runs, then it fails with "run models
  fetch" (never uses partial files).

### P3 — Select the model for a project or as a global default
As a developer, I want `models use` to switch the embedding/rerank model for the current
project (or for new projects with `--global`), so that provider choice is explicit.

**Why this priority:** model choice changes `model_id`, invalidates the vector cache and
ANN; it must be deliberate and scoped.
**Independent test:** inside a project, `docsbase models use embed bge-small-en-v1.5`
writes `[hybrid.embedding]` in `.docsbase.toml` and leaves `[hybrid.reranker]` untouched;
`docsbase models use rerank jina-reranker-v1-turbo-en --window 50` writes only that stage;
outside a project both fail unless `--global` is passed.
**Acceptance scenarios:**
- Given a project directory, when `models use embed <model>` runs without a scope flag,
  then `.docsbase.toml` gets `[hybrid.embedding]` only.
- Given a project directory, when `models use rerank <model> --window 50` runs, then only
  `[hybrid.reranker]` changes.
- Given `models use` without a purpose, then it prints help and changes nothing.
- Given a command that tries to set both purposes, then it is rejected by the CLI shape.
- Given no project, when `models use` runs without `--global`, then it fails with a message
  explaining the required scope.
- Given both `--local` and `--global`, then the command fails.
- Given `--provider fastembed` and an unfetched model, then it fails and names
  `docsbase models fetch`.

### P4 — Offline embedding for index/backfill/search
As a developer, I want search and backfill to embed locally without network, so that
private corpora never leave the machine.

**Why this priority:** this is the product value; everything else enables it.
**Independent test:** with the model fetched and network disabled, indexing a project
produces vectors, `search_docs` returns dense results, and no network syscall is attempted
(the existing offline test suite stays green for the default build; a feature-gated test
asserts no fetch on the search path).
**Acceptance scenarios:**
- Given `provider = "fastembed"` with a fetched model, when the dense channel runs, then
  `model_id` is `fastembed/<name>@d<dim>@l2@r<rev8>@p<prompt_version>` and vectors are
  cached under it; a prefix change bumps `prompt_version` and therefore the key (FR-9).
- Given a missing model, when a project is opened, then it fails at open/search with an
  admission error (`docsbase models fetch …`).
- Given `dimensions` that differ from the registry, when config is loaded, then it fails
  before any embedding.

### P5 — Local rerank
As a developer, I want the reranker to run locally, so that the whole hybrid pipeline is
offline.

**Why this priority:** completes the pipeline; rerank is optional (window bounded).
**Independent test:** a fetched reranker changes the order of candidate documents and
returns `(index, score)` pairs; without it, config validation fails.
**Acceptance scenarios:**
- Given `[hybrid.reranker] provider = "fastembed"` and a fetched model, when rerank runs,
  then every candidate receives a score and the order matches scores.
- Given an unfetched reranker, when the project opens, then it fails with the fetch hint.

## 5. Functional requirements

- **FR-1 (must, structural).** The global config may contain `[providers.<name>]`; the
  project file is parsed by a **separate type without a `providers` field**, so
  `[providers]` in `.docsbase.toml` is a parse error mapped to `Admission` (not a
  post-merge check). Only the **global** `[providers.fastembed].runtime_path` participates
  in FR-11; a project file has no way to supply a library path.
- **FR-2 (must).** `docsbase connect` with no arguments prints provider status
  (`Unknown | NotConnected | Connected{version} | Broken{reason}`).
- **FR-3 (must).** `connect openrouter` reads `OPENROUTER_API_KEY` from the environment, probes
  `GET https://openrouter.ai/api/v1/key` with `Authorization: Bearer <key>` (validates the
  key and returns its limits; **0 model tokens**, no embeddings/rerank request), and
  records `[providers.openrouter]`. The probe uses a dedicated single-shot path (no retry
  wrapper): 401/403 → `Admission` (`check OPENROUTER_API_KEY`); transport/offline →
  `Admission` (retry). The key is never stored or logged. The `models use` probe makes one
  request per selected stage: an embedding of the fixed text `docsbase probe` for the
  embed stage and a rerank of (`docsbase`, `probe`) for the rerank stage — no retries, no
  other calls; cost is the provider's price for those few tokens.
  Feature matrix: `connect openrouter` is compiled under `hybrid-remote`; `connect
  fastembed`, the plain `connect` status, and `models fetch/list/remove` under
  `hybrid-local`; both features may be enabled together.
- **FR-4 (must).** `connect fastembed` installs ONNX Runtime **1.24.4** for the current
  target (`linux-x64`, `linux-aarch64`, `osx-arm64`, `win-x64`, `win-arm64`;
  macOS >= 14), verifies sha256 and size, installs atomically, and records
  `[providers.fastembed]`; supports `--check`, `--force`; `--local` is rejected.
  `connect` never selects a model.
- **FR-5 (must).** A closed model registry (name, task, repo, pinned revision, files,
  dim, pooling, quantization, output key, license, prefixes, prompt version) exists in
  code. The registry selects nothing; OpenRouter's existing stage defaults are unchanged.
  The file shape keeps `model` and `dimensions` optional; resolution is provider-aware:
  OpenRouter fills its documented defaults when they are absent, while for any
  non-openrouter provider a missing `model` is `Admission` (never inherits the OpenRouter
  default) and a missing `dimensions` is taken from the registry (an explicit value must
  match). The same rule applies to `[hybrid.reranker].model`. Every embedding/rerank row
  includes **at least** the four fastembed tokenizer files in `files[]`: `tokenizer.json`,
  `config.json`, `special_tokens_map.json`, `tokenizer_config.json`; rows may add files, but
  a missing one is a registry-invariant test failure, not a late inference error.
- **FR-6 (must).** `models fetch <name>` downloads only registry files at the pinned
  revision, verifies size+sha256 and enforces per-file/archive size caps, installs
  atomically under a lock, writes `.complete` last, is idempotent, and re-verifies
  file hashes when a cached model is opened (a modified cache is not trusted). A fetch of a
  complete cached revision takes the **shared** `.lock` (the same lock a loaded model
  holds), verifies and returns; it never takes the exclusive lock. Only incomplete installs
  take the exclusive install lock, so `remove`/`fetch --force` serialize against both a
  loaded model and a concurrent verification. Offline or mismatch → error with no partial
  install.
- **FR-7 (must).** `models list` reports registry entries, cached revisions, sizes and
  status; `models remove <name>` removes all cached revisions. A loaded model holds a
  shared lock on its cache directory; `remove` takes it exclusively and non-blocking, and
  on conflict fails with `Admission` (action: stop the daemon or pass `--force`). `--force`
  deletes anyway with a warning; a running process keeps its open handles and must be
  restarted (on Windows the OS may still refuse to delete a mapped file — surface that
  error).
- **FR-8 (must).** `models use` is purpose-first and single-purpose per invocation:
  `models use embed <model> [options]` or `models use rerank <model> [options]`.
  The purpose subcommand is required; **one model per invocation**, and setting both stages
  in one call is impossible by CLI shape (no `--embedding`/`--rerank` mixing).
  Options are scoped to the purpose: `embed` takes `--dims` (optional for fastembed —
  inferred from the registry and validated; required for OpenRouter and never defaulted by
  `models use`), `rerank` takes
  `--window`; both take `--provider`, `--local`, `--global`, `--dry-run`, `--path`.
  `--provider` may be omitted only when the model name is a local registry entry (provider
  inferred); an unknown name requires `--provider` (OpenRouter has no catalog).
  Scope: inside a project it writes `.docsbase.toml` by default (`--local` optional);
  `--global` writes the global config (defaults for new projects) and is required outside a
  project; both flags → error. `--path <dir>` overrides the project root for this
  invocation and is an error together with `--global`. Only the selected stage's table is
  written; the other stage is untouched. Validation: provider connected, model cached
  (fetch hint), dims/window in bounds. Probe per provider: OpenRouter under `hybrid-remote`, fastembed offline against
  the cached model; `models use` must work in a `hybrid-local`-only build.
- **FR-9 (must).** `provider = "fastembed"` constructs `Embedder`/`Reranker`; a **single
  canonical model-id function** (not two) is used by the embedder, `coverage()` and the ANN
  warm path: `fastembed/<name>@d<dim>@<l2|raw>@r<rev8>@p<prompt_version>`. `normalize`
  must be true for registry models.
- **FR-10 (must).** Asymmetric retrieval prefixes: `Embedder` gains
  `embed_query(&self, text: &str) -> Result<Vec<f32>>` (default: `embed([text])`).
  `daemon::tools::dense_candidates` (the search path) calls `embed_query`; backfill calls
  `embed` for passages. Registry entries carry `query_prefix`/`passage_prefix` (E5:
  `query: `/`passage: `; BGE: instruction/empty). A prefix change bumps `prompt_version`
  and therefore the canonical model id.
- **FR-11 (must).** Runtime resolution: `ORT_DYLIB_PATH` is read by docsbase itself; if it
  is unset, a connected `[providers.fastembed]` entry is required; path order is
  `ORT_DYLIB_PATH` → `providers.fastembed.runtime_path` → data-dir → admission error.
  `ort::init_from(path)` is the **first** ORT call (before any session), and a failed load
  is an admission error (the implementation must not let `ort::api()` panic on an
  uninitialized library).
- **FR-12 (must).** Error taxonomy: provisioning failures (missing provider/runtime/model,
  dims mismatch, unsupported target) are `Admission` with exactly one corrective action;
  transport/offline, hash/size mismatch and a corrupted cache are `Admission` fetch errors
  with exactly one action (retry, or `--force` after a hash failure) and leave nothing
  usable installed; inference/session failures after a successful load are `Internal`.
  No silent fallback to lexical/exact because of a local-provider failure.
- **FR-13 (should).** Lifecycle integration: `docsbase uninstall` removes installed
  runtimes **and the model cache entries owned by docsbase**; `fetch`/`connect` preflight
  free space (>= 1.5x expected bytes + 256 MiB) and fail with `Admission` before
  downloading, where expected bytes are the sum of `files[].size` for `fetch` and
  `target.archive_size + target.library_size` for `connect` (the two connect sizes are
  constants in the five-target table; fetch sizes are registry constants); the error names
  required and available bytes; a revision bump (`model_id` change) reports the
  re-embed/ANN-invalidate cost; `models list` shows provider state, selected model id and
  cache size (observability); provisioning under a running daemon notes that the daemon
  must reload/restart.

## 6. Non-functional requirements (ISO 25010)

- **NFR-1 (portability / offline default).** The default `cargo tree` contains none of
  `fastembed`, `ort`, `tokenizers`, `hf-hub`, `ureq`, `reqwest`; a CI gate asserts this.
- **NFR-2 (maintainability).** MSRV 1.88, edition 2024, `cargo fmt --check`, clippy
  `--all-targets -D warnings`, no `unwrap`/`expect`/`panic!` in `src/**`.
- **NFR-3 (security).** HTTPS with rustls; pinned revisions; sha256 for runtime and model
  files; size caps (model file <= 2 GiB, model total <= 3 GiB, ORT archive <= 256 MiB,
  extracted runtime <= 512 MiB); cache permissions 0700; the runtime is treated as executable code and
  is installed only by explicit `connect`; ONNX/tokenizer inputs are untrusted.
- **NFR-4 (resource efficiency).** `max_length` default 512, configurable batch size;
  `intra_threads` capped at `min(4, cores)`; fastembed 7.1.1 exposes `intra_threads` plus a
  raw `session_config` (no dedicated inter-op setter; inter-op stays at the ORT default).
  Model/runtime memory is excluded from `DenseCache.max_bytes`; a model instance is loaded
  once per **cache key** (canonical model id + `max_length` + `intra_threads` + runtime
  path), not once per process and not once per config. Target budgets verified in T8:
  RSS ≤ 700 MB with e5-small int8 + jina int8, embed p95 ≤ 250 ms per 512-token chunk,
  rerank p95 ≤ 200 ms for 50 documents on the CI runner class.
- **NFR-5 (reliability / idempotency).** `connect` and `fetch` can be repeated safely;
  concurrent fetches are serialized by a lock; an interrupted install leaves no usable
  partial state (`.complete` last, temp+rename).
- **NFR-6 (startup failure).** A config that selects fastembed with a missing runtime or
  model fails when the project is opened/searched, not mid-backfill.
- **NFR-7 (performance).** Local embed/rerank must not block async workers (`blocking::enter`
  contract); one model instance per cache key (same definition as NFR-4); no per-call model load.
- **NFR-8 (artifact size).** The 40 MiB binary budget (NFR-2 of the product design) excludes
  runtime and model caches; their sizes are documented in `docs/CONFIG.md`.

## 7. Data model

**Provider entry (global config):**

| Field | Type | Meaning |
|---|---|---|
| `name` | table key | `fastembed`, `openrouter` |
| `enabled` | bool | provider prepared on this machine |
| `runtime` | string? | `fastembed`: installed ONNX Runtime version |
| `runtime_path` | string? | optional override path |

**Model registry entry (code):** `name`, `task` (`Embedding|Rerank`), `repo`,
`revision` (HF commit sha), `dim`, `pooling` (`Cls|Mean`, embedding only), `quantization`,
`output_key`, `license`, `files[]` (`path`, `size`, `sha256`; **authoritative** — includes
the ONNX and tokenizer/config files), `query_prefix`, `passage_prefix`, `prompt_version`.
`onnx`/`additional[]` are derived views for the fastembed constructors, not a second
source.

**Model cache:** `<cache>/<name>/<revision>/` with registry files plus `.complete`; a
`.lock` file is held shared by a loaded model and exclusively by `models remove`; the
revision is part of the path so updates never mix vectors.

**Selection (project or global config):** `[hybrid.embedding]` (`provider`, optional
`model`/`dimensions`, `normalize`) and `[hybrid.reranker]` (`provider`, optional `model`,
`window`); absent values are resolved per provider (FR-5).

**Cache key:** `model_id = fastembed/<name>@d<dim>@<l2|raw>@r<rev8>@p<prompt_version>`.

## 8. Interfaces

**CLI**

| Command | Flags | Result |
|---|---|---|
| `docsbase connect` | — | status table; `--local` rejected |
| `docsbase connect openrouter` | — | env key validated; global provider entry written |
| `docsbase connect fastembed` | `--check`, `--force` | runtime installed; provider entry written |
| `docsbase models list` | — | registry + cached/missing |
| `docsbase models fetch <name>` | `--force` | pinned files installed; `--force` retries a hash failure |
| `docsbase models remove <name>` | `--force` | cache removed; refuses while locked |
| `docsbase models use embed <model>` | `--provider`, `--dims`, `--local`, `--global`, `--dry-run`, `--path` | `[hybrid.embedding]` written or printed |
| `docsbase models use rerank <model>` | `--provider`, `--window`, `--local`, `--global`, `--dry-run`, `--path` | `[hybrid.reranker]` written or printed |

Feature matrix: `connect fastembed` and `models fetch/list/remove` need `hybrid-local`;
`connect openrouter` needs `hybrid-remote`; `models use` is available under either feature
and dispatches its probe per provider; both features may be enabled together; the default
build has none of them.

**Config files:** global `config.toml` (`[providers.*]`, optional `[hybrid.*]` defaults);
project `.docsbase.toml` (`[hybrid.*]` only).

**Errors:** admission errors carry `provider`, `model`, `action` (e.g. `docsbase connect
fastembed`), and never contain keys or file contents.

## 9. Measurable success criteria

- **SC-1.** Default build: `cargo tree` gate passes; `cargo test` green.
- **SC-2.** `connect fastembed` on a clean machine installs the pinned runtime with a
  matching sha256 and writes `[providers.fastembed]`; a second run does no download.
- **SC-3.** With no provider entry, a fastembed config fails with exactly the connect hint.
- **SC-4.** `models fetch` installs all registry files, verifies hashes, is idempotent,
  rejects a file/archive over its size cap, and leaves no partial install when
  interrupted/offline.
- **SC-5.** `models use embed|rerank <model>` is single-purpose: one stage per invocation,
  purpose-specific options only (`--dims`/`--window`, `--path` without `--global`), scope
  matrix (project default, `--local`, `--global`, outside-project error, both-flags error),
  provider-specific probe (fastembed offline, OpenRouter single-shot under `hybrid-remote`),
  and it never rewrites `[providers]` or the other stage.
- **SC-6.** With runtime+model prepared, embedding and rerank run offline, `model_id`
  contains the revision, and cached vectors are reused after restart.
- **SC-7.** The ignored live test (connect/fetch/embed/rerank on a real model) passes on a
  machine with network, and the ledger records versions, hashes, sizes, latency and RSS.
- **SC-8.** Docs updated: ADR-17, this spec, `docs/CONFIG.md`, README, SECURITY, CHANGELOG.
- **SC-9.** Query/passage prefixes: search calls `embed_query`, backfill calls `embed`; a
  test fails if a registry prefix is dropped or applied to the wrong role (FR-10).
- **SC-10.** One canonical model id: `coverage()` reaches 100% and the ANN warm key equals
  `embedder.model_id()` for fastembed (no write-A/read-B key split) (FR-9).
- **SC-11.** `models use` works in a `hybrid-local`-only build (fastembed probe offline);
  `models remove`/`uninstall` handle runtime and model caches; a re-pin reports the
  re-embed cost (FR-7, FR-13).

## 10. Assumptions & challenges

| Assumption | Adversarial question | Resolution |
|---|---|---|
| ORT 1.24.4 can be downloaded per platform and loaded with `ort-load-dynamic` | What if `ort` rc.13 changes the dynamic-loading API or the prebuilt is unavailable? | `ort v2.0.0+` maps to ORT 1.24.4 (`api-24`); five assets exist; pin both; a live test + `--check`; `ORT_DYLIB_PATH` fallback |
| Pinned HF revision + sha256 is enough provenance | What if HF rewrites LFS objects or a repo is deleted? | Revision is a commit sha; sha256 is in-code; `fetch` fails closed; registry update is a code change |
| `[providers]` only in global config | What about a project checked into a repo with a provider entry? | Explicit validation error; machine capabilities are not repository state |
| No default model | Is the UX acceptable? | `models use embed <model>` / `models use rerank <model>` is explicit; `connect` prints the exact snippet; defaults would hide re-embedding costs |
| 14-day cooldown allows `fastembed 7.1.1` | What if 7.1.1 has a bug fixed in 7.2, or we need file-based embedding loading? | No file-based embedding path exists at MSRV 1.88 (7.5 still uses `Vec<u8>`; 7.5.0 itself declares 1.88 but pins ort rc.15, which requires 1.92); budget one model copy in RSS; upgrade is an MSRV task |
| No weights in the binary | Does `fastembed` embed any model? | Only code; `UserDefinedEmbeddingModel` is built from fetched files |
| BYO models are data, not code | Does `fastembed` only support its typed catalog? | Its built-in `EmbeddingModel`/`RerankerModel` enums are not used; both paths call `try_new_from_user_defined`. Any model with the standard ONNX contract (inputs `input_ids`/`attention_mask`[/`token_type_ids`], output `last_hidden_state` or `text_embeds`), HF `tokenizer.json` files, and Cls/Mean pooling is usable by adding a registry row (repo, revision, sha256, dim, pooling, prefixes); no source change. Exotic heads, custom pooling, sparse models, and non-ONNX repos are out of scope. |
| `models use` can rewrite TOML without `toml_edit` | Are comments lost? | Known limitation, printed by the command; no new dependency in v1 |
| Oniguruma (C) builds on all CI targets | Windows/macOS toolchains? | Already build bundled sqlite3; CI matrix proves it in T7 |

## 11. Out of scope

GPU backends, image embeddings, model auto-update, model sharing between machines,
MCP management tools, `docsbase serve` model endpoints, quantized-on-the-fly conversion.

## 12. Open questions

- **OQ-1.** Exact ORT 1.24.4 release URLs/sha256, archive sizes and extracted library
  sizes for the five targets — a **T2 deliverable** (official Microsoft release archives;
  macOS x86_64 is not published). Until filled, preflight tests use a fake `Target`; SC-2/
  SC-7 cannot be completed without it.
- **OQ-3.** Live CI run cadence for a real model — **resolved 2026-10-26 by human ruling: manual only.** `tests/hybrid_local_live.rs` stays `#[ignore]` and keeps NO workflow of its own (a scheduled workflow was considered and explicitly declined); SC-7 evidence is the recorded live run in `progress.md` (T8). Never per-PR.
- **OQ-5.** Multilingual default: E5-small int8 (118 MB, prefixes) vs bge-small (English,
  133 MB). Proposed: list both; docs recommend E5 for RU/EN; no automatic default.
- **OQ-7.** Mixed providers per stage (fastembed embedding + OpenRouter rerank): allowed by
  config and written with two separate invocations (`models use embed …`, then
  `models use rerank …`); no command sets both stages at once.


## Delta 2026-11-08 — Full CLI distribution

Официальный CLI на Linux/Windows/macOS включает local и remote providers
эмбеддингов/реранкинга: Cargo feature bundle `cli-full` включает
`hybrid-local` и `hybrid-remote`. Release и native CI используют этот же bundle.
Cargo default=[] остаётся lean/source конфигурацией; NFR-1 о её dependency tree
сохраняется. Наличие provider в бинарнике не включает его использование без
явного runtime config; модели и ONNX Runtime устанавливаются отдельно.

Acceptance: из извлечённого release archive `models fetch --help` доступен,
а `connect openrouter --check` без ключа доходит до ошибки отсутствующего
OPENROUTER_API_KEY, а не до missing-feature ветки. Проверка герметична и не
скачивает модели/runtime, не отправляет запросы. Linux сохраняет static/40 MiB
бюджет. Исправление не публикует новый release автоматически.


## Delta 2026-11-09 — C11: source-build CI cadence

SC-1/SC-11 и feature-off contracts сохраняются. Полный поставляемый cli-full
проверяется required native jobs на3ОС; lean dependency tree — required Linux.
Lean full suite, local-only/remote-only selections, powerset и combo lint теперь
собраны в одну weekly/manual feature-compatibility job. Ошибка отдельного source
cfg может попасть в main и обнаружиться позже (до недели); manual --ref позволяет
проверить ее заранее. Прежнее T7 требование сделать linux-local required явно
заменено этим пользовательским решением. Модели/live проверки по-прежнему
manual/ignored, сборка/providers/runtime behavior не меняются. См. ci-testing C11.


## Delta 2026-11-11 — локальная Web-панель

По ТЗ `docs/specs/local-web/requirements.md` прежний предел 40 МиБ для
бинаря/поставки снят. Размер бинаря, встроенного frontend и архива продолжают
измеряться; новый произвольный предел не вводится. Прежние записи бюджета
выше — исторические. Ограничения RAM, очередей, IPC и поисковых операций
сохраняются. `cli-full` включает optional feature `web`; Cargo default=[]
остаётся без HTTP frontend. Rust 1.88; frontend собирается явно до Cargo.

## Delta 2026-11-27 — NFR-4, resolved inference policy

The FastEmbed owner resolves `batch_size` and `intra_threads` from global
`[providers.fastembed]`. Omission keeps batch size 64 and the captured
`min(4, available CPUs)` thread default. An explicit positive representable
thread count replaces that default. The effective view and constructed stages
use the same immutable settings. Neither knob changes the persistent model
recipe or the vector cache ID. Runtime replacement retains existing model
handles and their shared file lease until the last consumer releases them.

## Delta 2026-12-20 · FR-3 · OpenRouter rerank probe

`models use rerank` sends the query `docsbase` with two fixed documents,
`probe` and `docsbase`, in a single request. It asks for both scores and
requires one per document before saving the model. See
[RIG3](../rig-providers/requirements.md#delta-2026-12-20--rig3).
