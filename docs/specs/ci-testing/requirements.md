# CI testing

## Delta 2026-11-08 — C1: observe the current suites

This delta establishes measurements before changing test semantics or routing.

- **FR-1:** Every existing functional test invocation in `ci.yml` retains its
  features, target selection, assertions, ignored-test policy and required-check
  status. Release/nightly workflows and timing budgets are unchanged.
- **FR-2:** Each invocation gets separately measured preparation (`--no-run
  --timings`), inventory (`-- --list`) and execution phases. Cargo remains the
  test runner. Preparation does not claim to precompile doctests or release
  builds launched by tests.
- **FR-3:** Record the exact command, revision/run/attempt/job, platform, reported
  cache-hit value, selected non-secret build settings, elapsed wall time and
  exit code. Stream UTF-8 execution output even with a legacy stdout encoding,
  and periodically report progress during
  quiet periods. Preserve the child failure as a failing CI step.
- **FR-4:** Save flushed logs and phase state from the beginning of a command;
  collect stable libtest target durations/counts and inventory names without
  claiming individual-test durations. Publish a job summary and diagnostic
  artifacts on success or failure. Interrupted state and artifact upload after
  runner termination are best effort, never a guarantee.
- **FR-5:** Document current test routing and measurement limits, including
  hidden artifact builds, compile/fixture/execution overlap, cache-hit ambiguity
  and the distinction between this first delta and the planned CI structure.

## Success criteria

- **SC-1:** Automated checks prove nonzero exit propagation, retained output,
  inventory and target-summary parsing, and missing-executable diagnostics.
- **SC-2:** A real MSRV `cli-full` prepare/inventory/execution sequence succeeds;
  before/after suite selection is identical. Native PR CI validates all three OS.
- **SC-3:** No production code, Cargo dependencies, test baselines or test
  assertions change. No tests move to scheduled-only execution in C1.

## Delta 2026-11-09 — C2/C3: small fixtures and isolated performance checks

- **FR-6 (C2):** Empty-query and dimension-mismatch ANN checks use a small,
  valid index with nonzero vectors. A valid-query control must succeed; empty,
  shorter and longer queries must retain their error assertions. Keep test names.
- **FR-7 (C2):** Preserve the 5,000-vector/64-dimension recall and persistence
  scenarios, query/fetch counts and recall thresholds. Exact/approximate ID
  intersection may use a set without changing which hits count.
- **FR-8 (C2):** No production/dependency/baseline/budget change. Demonstrate
  that accepting invalid queries makes the validation tests fail. Measurements
  compare test execution separately from compilation, without a CI speedup claim.

### C3 selection revision — 2026-11-09

Cargo-native opt-in selection replaces the initially planned metadata selector.

- **FR-9 (C3):** Nightly runs the entire `perf_budget` target exactly once in
  release `cli-full`, with `--test-threads=1`. It must not run again in the
  remaining release suite. Preserve all performance assertions and budgets.
- **FR-10 (C3, revised):** Mark only `perf_budget` as opt-in in Cargo.toml.
  Keep the normal Cargo release invocation for every other default target,
  including future integration/bin/example targets and doctests. Preserve
  Cargo failure handling; no custom selector or runner.
- **FR-11 (C3, revised):** Keep PR jobs/triggers/features/search gate and
  schedules unchanged. The six performance tests no longer appear as ignored
  entries in default Linux debug suites; nightly release still executes them.
  Linux PR CI and nightly explicitly lint `--test perf_budget`, retaining
  pre-merge checking of that Linux-only code. Preserve test bodies, ignore
  attributes and all functional executions. Document this selection change.

### Success criteria for this delta

- **SC-4:** C2's invalid-acceptance mutation fails both named tests; restored
  small-fixture tests and the complete `ann_recall` target pass on Rust 1.88.
  Native PR CI, full clippy and fmt pass.
- **SC-5 (C3, revised 2026-11-09):** Verify real default inventories before/after:
  perf exactly once in its explicit group, every other target/name retained by the
  ordinary suite. Check the Cargo target-metadata delta (profile-independent),
  execute all isolated release performance tests, and run the full functional
  suite in native PR CI. Validate explicit compile/lint coverage and workflow
  syntax. A controlled MSRV release Cargo probe must confirm new targets
  still auto-discover and compile errors in the opt-in target are caught by explicit checking. No metadata helper or
  implementation-mirroring configuration unit tests are required.

## Delta 2026-11-09 — C4: install subprocess failure diagnostics

- **FR-12:** When the install fixture's launcher exits unsuccessfully, include
  its complete `Output` (exit status, stdout and stderr). Keep the command,
  success assertion, copy behavior and existing ETXTBSY-only retry unchanged.
  An empty-stderr macOS failure is an observation, not a diagnosed product bug;
  neither diagnostics nor a passing rerun may be described as fixing its cause.
- **SC-6:** Existing install suite, fmt and Clippy pass; fresh task review and
  final-head native CI pass. No production change or new retry/timeout.

## Delta 2026-11-09 — C5: observable daemon ANN refresh

- **FR-13:** Preserve refresh policy and behavior: a configured embedding
  warms only when hybrid is enabled and ranking is RRF; use the resolved model
  and project. Configuration errors/missing embedding still skip the worker.
  Warm and project-cleanup failures must not suppress subsequent cleanup.
  Existing callers keep detaching the background worker; defaults and config
  resolution remain unchanged.
- **FR-14:** Give the private refresh boundary a completion handle and an
  injectable warm operation. Tests observe the actual worker/config/cleanup
  path without global hooks. A gated positive control proves the worker runs
  asynchronously and cleanup follows warm. Negative lexical/default-lexical
  and disabled-hybrid checks prove zero warm calls after confirmed completion,
  instead of waiting a fixed interval for absence of READY.
- **FR-15:** Verify real stale-temp cleanup and disk-budget cleanup, including
  continuation after injected warm failure and real project-cleanup failure.
  Use a small per-fixture disk budget, not a public test-only config setting.
- **FR-16:** Retain real default ANN admission coverage: below ANN_MIN_VECTORS
  remains exact; at the threshold refresh builds/publishes an ANN. Produce the
  corpus in one Markdown file and verify actual stored chunk counts. Observe
  completion passively so the test cannot start the build it claims to detect.
  Keep existing large recall/scale tests and numeric thresholds unchanged.
- **FR-17:** No new dependencies, jobs, public API/config knobs or global test
  state. Any remaining timeouts are real watchdogs that finish on observed
  progress; no performance-policy or numeric budget relaxation.
- **SC-7:** MSRV cli-full policy/default-boundary tests pass. Controlled policy
  and cleanup mutations fail their named tests; restore source before final
  verification. Record baseline/after execution separately from compilation.
  Full/explicit-performance Clippy, fmt and native CI pass.
- **SC-8:** Fresh C5 task and final branch reviews have no unresolved
  Critical/Important findings. Prepare a green PR; merging stays human-only.

## Delta 2026-11-09 — C6: compact ANN search-path fixture

- **FR-18:** Replace growing repeated-text documents in `hybrid_rank_ann` with
  short unique documents. Retain 600 main documents, 20 small documents and
  64-dimensional normalized spread embeddings; assert one stored chunk per
  document and distinct content hashes. Retain real indexing, backfill,
  background build, persistence/load and search through `search_docs_with`.
- **FR-19:** Preserve the build gate, RAII release, real watchdog and ANN-served
  counter controls. While the build is gated, search must return the same ten
  paths as an ANN-disabled exact control, without increasing the ANN counter.
  Published ANN must serve repeatable ten-result searches. A small published
  graph below `MAX_HITS` must report insufficient candidates, return the exact
  fallback result, and not increase the ANN-served counter.
- **FR-20:** Keep the single debug test target (global gate isolation), query,
  fetch/limit, per-fixture admission setting and all numeric production defaults,
  recall thresholds, large scale/default-boundary suites and CI routing intact.
  No production changes, new dependencies or global hooks. Retain project roots
  through searches and release DB handles before cache directories.
- **SC-9:** Record old/new execution separately from compilation, including
  temporary fixture/build phase probes. New fixture assertions fail with the
  old corpus; controlled read-path/fallback mutations fail their expected
  assertions. Restore source before final target/related tests, full and
  explicit performance Clippy/fmt and native CI. Fresh task/final reviews have
  no unresolved Critical/Important findings; prepare a green PR, human-only merge.
  Shared-runner timings alone establish no overall CI speedup.

## Delta 2026-11-09 — C7: deterministic config-writer and lock tests

- **FR-21:** Preserve config-lock behavior: real fd-lock exclusion, data-dir
  lock location/path naming, bounded retry count/delay, error propagation and
  guard lifetime. A private/internal per-call wait seam uses `thread::sleep`
  in production; tests may observe retries and advance by releasing a held
  lock without waiting real time. No public configuration knob/global hook.
- **FR-22:** Replace model-writer sleep ordering with an observed interleaving:
  A owns the real lock and has not published its embedding; B attempts that
  same lock and confirms contention; only then A publishes and releases; B
  resumes, re-reads under the lock and preserves both stages. Verify complete
  persisted values, unrelated sections and ranking, not mere stage presence.
  Keep project/global write behavior and exercise the default production entry.
  Channels/joins are per-fixture; errors/panics release gates, with real watchdogs.
- **FR-23:** Lock-policy tests keep real OS locks but record requested waits.
  Exhaustion must not run the write; every failed attempt requests the existing
  delay; releasing the held lock during a retry permits the write exactly once.
  Assert lock placement remains outside the project root. No fixed test sleep
  or elapsed-time assertion establishes ordering or retry correctness.
- **FR-24:** Keep read/merge/write/fsync/rename, provider validation and actual
  CLI behavior unchanged. No dependencies, numeric defaults, performance-budget,
  workflow or baseline changes. Watcher/HTTP-backoff audits remain separate.
- **SC-10:** Reproduce the old test's blind spot with a pre-lock-read mutation;
  the replacement detects stale-read, missing exclusion and retry-policy
  violations by expected assertions. Restore source before final models/config
  lock suites, relevant CLI integrations, full/perf Clippy and fmt. Native CI
  and fresh task/final reviews pass; prepare a green PR, merge human-only.

## Delta 2026-11-09 — C8: observed stale-schema watcher refusal

- **FR-25:** Replace the stale-schema watcher's fixed2.5s absence check with
  observed progress. Retain a real daemon, native notify backend, existing
  README edit and actual debounce. First prove a healthy edit updates committed
  SQLite chunks/generation and searchable content. After downgrading the stamp,
  add a fresh Markdown witness path and observe new terminal failed watcher
  jobs for the project/changed paths with the rebuild instruction. The fresh
  path must not exist before the stale edit; do not assume two paths share one
  batch or identify a raw OS event beyond the consumer evidence available.
- **FR-26:** After confirmed refusals, search remains refused with the rebuild
  hint; schema stays stale. Generation, document identities/hashes and chunk
  texts remain unchanged, and a newly opened physical index still serves the
  healthy control but not stale edits. Do not let observers trigger indexing.
- **FR-27:** Use existing persisted failed-batch diagnostics, no production
  code, public API, test hooks, dependencies, workflow/default/budget/baseline
  changes. Normalize diagnostic paths through the filesystem on all native OSes.
  Poll conditions under a real watchdog; no mandatory sleep proves completion.
- **SC-11:** Reproduce an old-test false negative with silently ignored stale
  batches. New test detects ignored work, missing/corrupt path diagnostics,
  stale admission bypass/restamping and index-data changes via named assertions.
  Restore mutations before final affected suites/full+perf Clippy/fmt, native
  CI and fresh task/final reviews. Prepare a green PR; merge human-only.
  Improved sensitivity is separate from any whole-CI timing claim.


## Delta 2026-11-09 — C9: deterministic HTTP retry policy

- **FR-28:** Keep the public synchronous retry entry, transport/client wiring,
  four total attempts, 250ms exponential base, 4s backoff cap, existing jitter
  generation and 30s Retry-After cap unchanged. A private per-call sleep/jitter
  boundary supplies the actual production functions; no public API, global
  clock, config, dependency or workflow change.
- **FR-29:** Record ordered POST/jitter/sleep events without wall-clock waits.
  Cover absent/zero/nonzero/at/over-cap Retry-After on429, cap before jitter,
  fallback progression through header overrides and transport failures, every
  documented retryable status, immediate2xx/nonretryable termination, four-try
  HTTP/transport exhaustion and the last error category/message/source. Every
  attempt must retain URL/headers/body. Expected delays are literal values,
  independent of the implementation's constants/calculation. The4s backoff cap
  is unreachable in the existing four-attempt budget and stays unchanged.
- **FR-30:** Move the two real-wait client exhaustion cases into stronger unit
  policy coverage. Retain ordinary client wiring through a503 retry/success
  smoke, accurate429 retry smoke, nonretryable errors, recorded provider
  request/response fixtures and blocking guard. Unit policy tests remain in
  required cli-full native CI; no budgets/baselines/feature routing changes.
- **SC-12:** Demonstrate the old zero-header test passing when Retry-After is
  ignored. New tests detect controlled header/cap/backoff/jitter/wait/budget/
  last-error violations by their expected failures. Restore source before
  full library/provider-related suites, full/perf Clippy and fmt. Record
  execution separately from preparation and account for test inventory changes.
  Fresh task/final review and native CI pass; prepare a green PR, human merge.


## Delta 2026-11-09 — C10: explicit static artifact build and checks

- **FR-31:** Make only the Linux artifact test target opt-in (`test = false`).
  Retain its two static-link/40MiB checks and target-dir routing, but remove
  nested Cargo builds and all binary fallbacks. A missing/non-file artifact
  gives the explicit build-first instruction. The standalone checker consumes
  a prebuilt file; file existence alone is not proof of source freshness.
- **FR-32:** Required Linux CI explicitly runs locked `cargo release-static`
  once before the artifact checks; nightly and Linux release use the same
  build-before-check contract. Failed builds stop subsequent checks. Preserve
  canonical cli-full, target/rustflags/release profile and budgets. Verify both
  providers in the actual static binary offline, retaining the existing debug
  CLI and packaged release smokes. Keep required job names/triggers and all
  non-artifact functional/performance selections unchanged. Remove duplicate
  artifact execution from the default full/lean/release functional suites.
- **FR-33:** Explicitly lint the opt-in artifact target in required Linux and
  nightly, alongside the existing opt-in perf lint. Preserve Cargo discovery
  of every other target and doctest. Artifact validation requires an ELF header,
  nonempty ldd diagnostics and its documented exit0/1, and rejects dynamic
  library dependencies; GNU ldd may return1 for a valid static executable.
  No crates, production changes, configuration knobs, baselines or budgets.
- **FR-34:** Required Linux records the static release build separately from
  checker preparation/inventory/execution, using the existing observer. Keep
  reports/heartbeats/exit propagation and always-uploaded diagnostics; do not
  overwrite the build report with the checker preparation report.
- **SC-13:** Record the original nested-build execution and isolated ldd
  predicate blind spot on non-ELF input (not a production build defect). Verify
  real static cli-full build, both providers and both artifact checks; controlled
  missing/empty/oversized/non-ELF/dynamic files must fail, and validators must
  not invoke Cargo. Prove explicit compile/lint coverage and account for the
  exact default-vs-opt-in inventory/metadata delta. Restore all probes before
  final checks. Workflow syntax, affected tests/lints and native PR CI pass;
  fresh task/final reviews have no unresolved findings. Prepare a green PR;
  human merge only. Measurements separate build from execution, no overall
  speedup claim from individual shared-runner observations.


## Delta 2026-11-09 — C11: required shipped CLI and periodic source compatibility

- **FR-35:** Keep exactly docs/linux/macos/windows in ci.yml, with its original
  PR/push-main/manual triggers, required-check names and every existing native
  step unchanged. Full cli-full functional tests, opt-in artifact/perf lint,
  static build/check/provider smokes, search gate and diagnostics remain required.
  Repository protection already requires these four; do not modify settings.
- **FR-36:** Consolidate former linux-hybrid/linux-local checks into one Ubuntu
  feature-compatibility job in a separate workflow: Monday04:17UTC and manual,
  no PR/push trigger. Preserve all13 Cargo/observer steps byte-for-byte in their
  order: remote/local/combined lints, existing depth2 powerset excluding cli-full,
  remote/local feature-sensitive selections and the full lean suite. Reuse one
  checkout/toolchain/cache, Rust1.88, slack3, existing observer suites and always
  upload. One60minute aggregate job replaces two30minute jobs; test budgets do
  not change. Fail normally, no continue-on-error, secrets or live models.
- **FR-37:** Keep the cheap lean dependency boundary in required Linux. Capture
  plain-color locked normal dependency output before checking the same eight
  forbidden crates. Producer failure and an empty graph must fail, never print
  a false success; preserve the graph in always-uploaded diagnostics. Heavy
  feature-off compilation/runtime regressions may now be discovered after
  merge, up to the weekly interval; manual runs permit earlier checks.
- **FR-38:** Record this user-approved cadence tradeoff in constitution and
  affected provider specs. cli-full remains the shipped profile on all3OS;
  lean/individual/combo configurations remain source compatibility contracts.
  Supersede the old T7 linux-local-required instruction explicitly. Preserve
  runtime behavior, feature manifest/dependencies, ignored/live policy, release,
  nightly, performance routing, baselines, profiles and numeric test budgets.
- **FR-39:** Preserve Cargo discovery and exact native/feature test inventories.
  New compatibility workflow has contents:read only, separate concurrency and
  one job; it runs weekly even without source changes (no gate job). No new
  runner framework or cross-platform feature matrix. Build dependencies/tooling
  may download; model/service tests remain hermetic as before.
- **FR-40 (scope revision):** Repair the framing fixture exposed by the local
  lean run: index two tiny documents through real CLI direct mode, replace the
  target with escaping-heavy data before daemon/watcher startup, and keep the
  raw size equal to the fixture config cap while escaped data exceeds the public
  frame cap. Assert a daemon Protocol error and a successful next get_doc on
  the same connection; a client Transport overflow must fail. Preserve the
  test name, real daemon/wire path and all production/default timeouts. No
  production changes. Prove the old assertion blind spot with a weakened
  server guard, restore it byte-for-byte and rerun final checks.
- **SC-14:** Structural comparison proves four existing native jobs unchanged
  except the added cheap gate,13 moved steps identical and nightly/release
  unchanged. Reproduce the old tree-error false success, verify producer/empty/
  forbidden/safe controls and a real lean tree. Execute the consolidated feature
  commands locally on Rust1.88; compare all3profile inventories to the merged
  base and validate workflow syntax/observer regressions. Final native PR CI has
  exactly four green jobs and unchanged case inventories/counts, including
  both explicit Linux artifact checks. Attempt new-workflow manual dispatch if
  available; record GitHub's default-branch registration limitation without
  claiming execution. If local latency is red with unchanged production code and
  also red in isolation, preserve that evidence and validate the full unchanged
  compatibility job on GitHub hardware (an isolated registered-workflow driver
  ref is allowed with identical app/test/job blobs, never merged). No baseline,
  factor, skip or gate change in delivered CI. Fresh task/final reviews pass;
  ready PR, human merge.


## Delta 2026-11-11 — Local Web distribution

The local Web specification supersedes the earlier 40 MiB executable ceiling.
Static linking and artifact routing checks remain; executable, embedded bundle
and compressed distribution sizes are measured without a replacement ceiling.
The official `cli-full` profile includes `web`; lean Cargo defaults remain lean.

## Delta 2026-11-13 — C12: read-only watcher assertions

- **FR-41:** Проверка committed search results в watcher fixture использует
  read-only ReadIndex и не требует writer ownership/repair. Исходные config,
  stale-recovery, SQL/generation и hit assertions сохраняются; retry/ignore нет.
- **SC-15:** Настоящий живой writer детерминированно вызывает LockBusy у старого
  helper; read-only observer при нём проверяет1committed hit и0missing hits.
  Watcher/config/index regressions, fresh reviews и native CI/inventory green.
  Это исправляет observer contract; причина transient lock исходного CI неизвестна.

## Delta 2026-11-13 — C13: release lease assertions (#143)

- **FR-42:** Lease/pin assertions в hybrid_jobs, cache_settings и ann_lifetimes
  выполняются и в настоящем release profile без debug-only production API.
  Сохраняются исходные model keys, counts, TTL и момент наблюдения при embedding.
  Test observer читает существующую SQLite DB без создания, eviction или записи.
- **SC-16:** Зафиксировать E0599 RED; выполнить все три targets в release и debug,
  lean release probe и полный cli-full release functional suite. Debug assertions
  в release выключены; никаких skips/threshold/default/API/dependency изменений.
  Fresh task/final reviews и четыре required native checks перед merge.

### C13 amendment 2026-11-13 — positive admission observation

- **FR-42 clarification:** admitted hybrid_jobs control использует fresh indexed
  fixture с прежним corpus/model/policy и проверяет ровно 4 leases при embedding.
  Sentinel u64::MAX не считается наблюдением; остальные counts/TTL/cleanup
  assertions сохраняются.
- **SC-16 clarification:** stronger exact-count assertion на старом shared fixture
  должна дать sensitivity RED до исправления fixture; затем focused GREEN.

## Delta 2026-12-03 — C14. Нативные проверки для программных изменений

- **FR-43.** На PR и push в main обязательная job `docs` проверяет пути между
  базой события и деревом, которое тестирует Actions. Если все изменения
  касаются Markdown-документации из списка в `docs/ci.md`, допускается
  пропустить `linux`, `macos` и `windows`. Имена required checks сохраняются.
- **SC-17.** Смешанные изменения, перенос кода в документацию, файлы тестового
  корпуса, SQL из specs и недоступная база запускают все три job. Ручной запуск
  всегда включает нативные проверки.

## Delta 2026-12-03 — C15. История Sync и пагинация на native CI

- **FR-44.** Проверка retention через демон создаёт больше различных успешно
  завершённых Sync, чем помещается в историю, и сверяет ID оставшихся записей.
  При старте следующей задачи допустим ограниченный повтор для отказа во время
  передачи слота и для повторно выданной квитанции предыдущей завершённой задачи.
  Покрытие лимита по умолчанию и настроенных лимитов v1/v2 сохраняется.
- **SC-18.** Для проверки `list_docs` реальный CLI индексирует `MAX_HITS + 1`
  файлов перед запуском демона. Клиент запрашивает завышенный лимит и проверяет
  пути первой страницы, курсор, единственный оставшийся документ и конец выдачи.

## Delta 2026-12-23 — C17. Параллельные проверки Windows

- **FR-46.** После [эксперимента C16](https://github.com/punkhomov/docsbase-memory-mcp/blob/58a51954bb2afec154ecd4f9e09401fcf82356d5/docs/specs/ci-testing/c16-timings.md)
  разделить только Windows между двумя машинами с Cargo и отладочной информацией
  `line-tables-only` для тестов. Для Windows это уточняет выбор целей C1 и
  структуру jobs C11. Сохранить полный набор `cli-full`, правила C14, имена
  обязательных проверок, события запуска, пороги и остальные платформы.
- **SC-20.** Объединение двух списков тестов совпадает с полным запуском на
  тех же исходниках без пересечения частей. Сверить результаты, включая
  ignored и doctests. Сохранить диагностику каждой части и проверку CLI.
  При запуске нативных проверок `windows` требует успеха обеих частей.

## Delta 2026-12-31 — C18. Ручная проверка macOS

- **FR-47.** На PR и push в `main` пропускать `macos` независимо от состава
  изменений. В защите `main` оставить обязательными `docs`, `linux` и `windows`.
  Это уточняет FR-35 и FR-43. Правила C14 для Linux и Windows сохраняются.
- **SC-21.** При ручном запуске `ci.yml` доступны все три платформы с прежними
  проверками. При автоматическом запуске `macos` пропускается без выделения
  машины. В `release.yml` сохранить зависимость публикации от сборки macOS.

## Delta 2027-01-01 — C19. Ожидания на общих раннерах

- **FR-48.** Функциональные тесты в CI ждут готовность по наблюдаемому
  состоянию или сигналу. Защита от зависания даёт минимум пять минут
  и сохраняет более длинные пределы. Это уточняет сохранение времени
  ожидания тестовой инфраструктуры в C1 и C17. Применить правило к Rust,
  Node, Playwright и проверкам артефактов на Python. Сохранить настройки
  приложения, проверки самих дедлайнов, пороги производительности,
  ограничения заданий CI и поведение при ошибках.
- **SC-22.** Проверить, что клиент интеграционных тестов в режиме CI
  получает успешный ответ после задержки дольше штатных двух секунд
  без повторной отправки запроса. Проверить отдельно локальный режим,
  `CI=true` и `GITHUB_ACTIONS=true`. Локальный таймаут IPC и штатный
  таймаут приложения остаются равны двум секундам.
