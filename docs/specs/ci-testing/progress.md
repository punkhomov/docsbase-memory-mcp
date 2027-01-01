# CI testing progress

## Delta 2026-11-08

- Task C1: complete (2026-11-08), local implementation/verification. Base
  `a293856` (#85). All six job names, triggers, runners, test selections,
  features, environments and timeouts verified unchanged. No product/test
  assertions, dependencies, baselines or scheduled workflows changed.
  RED: observer absent; later a nested helper summary counted twice (2 targets
  instead of 1). GREEN: six Python subprocess regressions. MSRV cli-full
  prepare/inventory/execute: exit 0; 877 inventory names, 859 passed /18 ignored,
  helper subprocess separately. Parser fix checked against the saved full log:
  859 passed /18 ignored /0 failed. Full clippy/fmt, actionlint and diff checks
  clean. Native execution and review rulings follow in PR close-out.
  Local measurements: prepare 65.271 s; inventory 0.556 s; execute 294.794 s,
  including artifact target 122.47 s with a nested static release build. These
  are one host/run, not a CI speedup result or a cold/warm classification.

  Ruling: first fresh C1 review — Spec FAIL / Quality CHANGES, one Important:
  inherited stdout encoding can reject UTF-8 diagnostics on Windows. RED
  reproduced with strict ASCII stdout and Russian/Japanese child output.
  Fix: configure observer stdout/stderr as UTF-8; console/log/state regression
  now passes. Scoped re-review: Important ADDRESSED; no new Critical/Important
  findings. Final branch review and native CI follow in PR close-out.

## Delta 2026-11-09

- Task C2: complete (local verification) on `ffeadf6` (#88 merged).
  Published network changes verified:
  Windows Actions log and diagnostic artifact download successfully. C1 Windows
  target timings identify hybrid_rank_ann 197.89 s, lib 197.25 s, ann_e2e
  150.45 s and ann_recall 67.73 s. These are one runner/run, not a CI p95.
  Before: two validation tests 24.16 s, Cargo preparation 0.52 s. After: both
  pass in libtest's 0.00 s resolution; full ann_recall 10/10 passes (54.32 s).
  Large quality/persistence scenarios and thresholds unchanged; high-fetch
  membership now uses a set. Mutation accepting empty/mismatched queries makes
  both tests fail (0 passed/2 failed); source restored byte-for-byte and both
  tests pass again. MSRV1.88 full cli-full clippy/fmt clean; production diff
  empty. Fresh task review and native CI recorded at PR close-out.
  Ruling: fresh C2 review — Spec PASS / Quality APPROVED; findings none.
  Native PR CI remains pending for final branch close-out.
- Task C3: complete (local verification). Use the Cargo-native opt-in target
  (selection revision dated 2026-11-09), retain
  explicit isolated perf and add a separate Linux PR/nightly Clippy invocation.
  Controlled MSRV Cargo probes PASS: default/new targets retained, explicit
  perf runs, and its deliberate compile error is caught by explicit Clippy;
  `--all-targets` alone omits it. Initial release-all preparation was stopped
  after observing expensive LTO across many unchanged targets; it is not a
  passing full-suite result. Validation uses actual before/after default
  inventories, the metadata selection delta, isolated release perf and full
  native PR functional CI, without changing any build profile or budget.
  Actual inventories PASS: 888 = 882 + 6 names, zero overlap; 64 = 63 + 1 target
  headers, including empty bin/doctest targets. Cargo metadata differs only at
  perf_budget.test (true -> false). The isolated release cli-full target runs
  all six tests: 6 passed/0 failed, 12.62 s execution (309.319 s wall including
  optimized compilation). Full cli-full Clippy and explicit perf Clippy pass;
  fmt, actionlint, original six Python observer checks and workflow
  jobs/triggers/runners/timeouts parity pass. No production/dependency/baseline
  changes; performance bodies/ignore attributes unchanged. Fresh C3 review,
  final branch review and native PR CI follow at close-out.
  Ruling: fresh C3 review — Spec PASS / Quality APPROVED; findings none.
  Final branch review and native PR functional CI remain pending.

- Task C4: complete (local verification). First native run42521642317
  at91d4701: macOS failed
  install_owned_artifacts at tests/install.rs:104 with empty stderr. The helper
  discarded exit status/stdout, so termination cause is unknown. Capture full
  Output while retaining the exact success assertion and retry behavior. No
  unconditional rerun/retry or timing-budget change is added to the test.
  Existing install target: 15 passed/0 failed; scoped cli-full Clippy and fmt
  pass. Fresh review and final-head native CI follow. This improves evidence
  for a recurrence and does not diagnose/fix the original termination cause.
  Ruling: fresh C4 review — Spec PASS / Quality APPROVED; findings none.
  Final-head native CI remains pending; original macOS cause remains unknown.

## Delta 2026-11-09 — C5

- Task C5: complete (local verification) on29ea686 (#90 merged).
  Replace the fixed30s lexical
  non-publication wait with observed warm calls and worker completion. Keep a
  real default ANN threshold test while reducing file count; no runtime knob,
  feature/profile, performance-budget or workflow change planned.
  Baseline original pair:2passed,68.11s execution (2.20s Cargo preparation).
  Initial four policy/cleanup cases:4passed,0.61s execution. Real below/at-default
  boundary:1passed,21.07s, with one file and asserted DB chunk counts.
  Full cli-full Clippy and explicit perf Clippy/fmt pass. All eight controlled
  mutations are caught by the expected assertions: unconditional/no warm,
  ignored enabled flag, skipped project/disk cleanup, early returns after warm
  or project-cleanup error, and lowered constructor threshold. Source restored
  byte-for-byte. Final restored library suite:254passed/0failed,38.05s.
  Relevant integration suites pass: config_runtime8, hybrid_jobs4, mcp_registry18.
  Final restored-source full/explicit-perf Clippy and fmt clean. No dependency,
  workflow, baseline or numeric runtime-default/budget changes. Fresh C5 and
  final branch reviews/native PR CI follow at close-out.
  Ruling: fresh C5 review — Spec PASS / Quality APPROVED; findings none.
  Native PR CI and final branch review remain pending for PR close-out.


## Delta 2026-11-09 — C6

- Task C6: complete (local verification) on6f8a74a (#91 merged).
  The old600-document fixture yields12660chunks/18,570,000body bytes;
  instrumented original test passes in55.87s (Cargo prepare15.33s).
  RED: new one-chunk-per-document oracle rejects12660vs600. Compact unique
  documents retain600paths/600chunks/64dimensions,9,000body bytes; small
  project20docs/chunks. Real build gate/persistence/read-path controls remain;
  add ANN-disabled exact oracles for gated search and insufficient fallback,
  ten published hits, checked fallback diagnostics and zero served-counter delta.
  Initial after8.08s; temporary phase probe7.07s (main indexing/setup0.401s,
  build/persist/load wait1.230s; old16.849s/9.895s). Phase boundaries differ in
  DB-open placement; no controlled A/B or whole-CI speedup claim.
  All5mutants fail their expected assertions: reordered build-time candidates,
  ANN bypass, counted/empty insufficient fallback, duplicate fixture text.
  Both sources restored byte-for-byte; subsequent exact-helper extraction
  fixes Clippy110lines without an allow or changed oracle logic.
  Full/explicit-perf Clippy and fmt pass. Restored related suites: ann_e2e1pass
  /1ignored104.54s, ann_recall10pass77.16s, hybrid_rank_ann1pass6.88s.
  No production/workflow/dependency/default/budget/large-quality-test changes.
  Fresh task/final reviews and native CI follow at PR close-out.
  Ruling: fresh C6 review — Spec PASS / Quality APPROVED; findings none.
  Final branch review and native PR CI remain pending for close-out.


## Delta 2026-11-09 — C7

- Task C7: complete (local verification); base revision d0fbc60 (#92 merged).
  Old writer test1passed0.42s; the stale-pre-lock-read mutant also passes
  it0.42s, proving the old ordering can miss lost updates. Original source
  restored. RED new tests lack the wait seams (E0425/E0061). GREEN new writer
  test1passed0.02s; paths group3passed0.01s plus child wrapper verification.
  A holds a real lock until B confirms failed acquisition, then publishes
  and releases before B's next attempt. Literal full-TOML expectations retain
  both stages/values/ranking/unrelated providers; project test uses the default
  production entry. Per-call FnMut wait callbacks record policy and control
  retries; production still sleeps with the same50x20ms policy and OS guards.
  All5mutants fail the expected assertions: stale read, early guard drop,
  omitted wait, write after exhaustion, wrong delay. Both candidate sources
  restored byte-for-byte and checked before final verification.
  Restored full library254passed0failed51.06s; CLI integrations39passed
  (cli_models23/config_runtime8/connect8). Full/perf Clippy and fmt/diff pass.
  No dependency/default/budget/workflow/baseline changes; actual CLI writes,
  data-dir routing and read/merge/fsync/rename behavior preserved. This fixes
  test sensitivity, not a newly reproduced production lost-update defect.
  Fresh task/final reviews and native PR CI follow at close-out.
  Ruling: fresh C7 review — Spec PASS / Quality APPROVED. Minor: identify
  d0fbc60 as the base, not C7's completed revision; wording corrected in-task.
  Native CI/final branch review remain pending for PR close-out.


## Delta 2026-11-09 — C8

- Task C8: complete (local verification); base revision d983f87 (#93 merged).
  Original stale-watch test1passed2.99s (Cargo prep17.29s); with silently ignored
  stale batches it still passes2.74s, demonstrating absent progress evidence.
  Source restored. New scenario retains README edit and adds healthy committed
  data/search control plus a fresh post-downgrade path. New terminal jobs after
  a project-scoped cursor acknowledge canonical paths across batches. Schema,
  generation/docs/hashes/chunks stay unchanged; fresh physical reader retains
  healthy content and excludes stale edits. No mandatory2.5s quiet period.
  New normal case1passed3.41s; stronger controls add a phase, no speedup claim.
  All5mutants fail expected assertions: silent stale batch, cached admission,
  restamp, corrupt stored hash, wrong refusal paths. Production watcher restored
  byte-for-byte; final test unchanged after verification. Healthy poll permits
  only the existing documented rebuild-marker transient; unexpected errors fail.
  Existing one-shot commit-fault child probe fires/retries/recovers, then proves
  stale refusal; its temporary test edits restored. Final affected suites36pass
  (admission_ux5/mcp_registry18/watch_retry5/watcher8), full/perf Clippy/fmt clean.
  Production/API/dependency/workflow/default/budget/baseline diff empty.
  Fresh task/final review and native PR CI follow at close-out.
  Ruling: fresh C8 review — Spec PASS / Quality APPROVED; findings none.
  Final branch review and native PR CI remain pending for close-out.


## Delta 2026-11-09 — C9

- Task C9: complete (local verification); base revision7317eeb (#94 merged).
  Original hybrid_openrouter20passed1.88s; its zero-header Retry-After case
  still passes when the header is ignored, demonstrating the old blind spot.
  Source restored. RED missing private timing helper (E0425); GREEN six new
  policy tests0.00s. Production delegates to the same loop with actual sleep
  and existing jitter, retaining defaults/statuses/error mapping and API.
  Ordered literal traces cover header zero/nonzero/cap/fallback, mixed retries,
  backoff progression, jitter, immediate terminal paths and four-try exhaustion.
  The final transport error retains its category/message/source.
  All8mutants fail at runtime: ignored/uncapped header, frozen backoff,
  omitted jitter/wait, extra attempt, previous error, wait after exhaustion.
  Candidate source restored byte-for-byte before final checks.
  Full library260passed36.99s; related config31/hybrid_config13/hybrid_models4/
  hybrid_openrouter18passed (326total). Selected prepare52.49s/inventory1.26s/
  execute38.27s; OpenRouter execution0.33s. Inventory delta exactly six units
  added, two exhaustion integrations moved, one429 smoke rename; other selected
  names retained. Default503 production-wait smoke and provider fixtures stay.
  Full/perf Clippy, fmt and diff checks pass. No new dependencies/public API,
  workflow/config/default/budget/baseline changes; no whole-CI speedup claim.
  Fresh task/final reviews and native PR CI follow at close-out.
  Ruling: fresh C9 review — Spec PASS / Quality APPROVED; findings none.
  Final branch review and native PR CI remain pending for close-out.


## Delta 2026-11-09 — C10

- Task C10: complete (local verification); base6453bac (#95 merged).
  Original artifact2passed396.41s, dominated by nested static rebuild; both
  tests request Cargo and contend. Isolated supplied non-ELF predicate probe
  passes the old filter with stubbed build, proving the new consumer boundary
  needs ELF checking; no malformed real production build was demonstrated.
  Opt-in artifact now reads only the prebuilt target path, without Cargo or
  fallback. Two original gates/names and40MiB preserved. Required Linux gets
  one explicit locked static build and offline provider smoke; nightly/release
  use the same build-first contract. Explicit Linux/nightly opt-in lint added.
  Compile-error probes prove artifact lint selection and build failure despite
  an existing valid binary; files restored byte-for-byte. Final static build
  prepare273.317s; checker prepare21.623/inventory0.434/execute0.407s, actual
  assertions2pass0.01s. Binary20064112bytes; real static linking/providers pass.
  All11input probes give expected outcomes, no Cargo invocation; includes bad
  files, dynamic dependencies, missing host fallback, ldd diagnostics/status0/1/2.
  Default full prepare234.676s/inventory2.101s; only artifact/two cases removed,
  both retained explicitly. All other test/target/doctest names unchanged.
  Metadata65targets retained, only artifact.test true->false; deps/features same.
  Full/perf/artifact Clippy, fmt/diff,6observer regressions and3workflow syntax
  checks pass. No production/dependency/profile/budget/baseline changes. Build
  and assertion measurements separated; no whole-CI speedup claim.
  Ruling: fresh C10 review — Spec PASS / Quality APPROVED; findings none.
  Final branch review/native CI follow at close-out. Complete nightly/release
  executions are unverified; syntax and shared local build/check/smoke pass.


## Delta 2026-11-09 — C11

- Task C11: complete (implementation/local functional verification; CI qualification
  pending); base6297305 (#96 merged). Four existing native/docs jobs/steps
  preserved, added cheap lean dependency boundary.13Cargo/observer steps moved
  unchanged into one weekly/manual Ubuntu job. Source support retained with
  explicit post-merge detection cadence; old linux-local-required ruling
  superseded. Actual branch metadata confirms four required contexts unchanged.
  Default tree producer-error/empty/safe/8forbidden controls pass; old conditional
  pipeline masks exit42. Plain real tree clean; no baseline/budget changes.
  Local7matrix checks and three feature lints pass; remote53/local48cases pass,
  all3profile inventories identical to C10 (lean708names). Initial lean failure
  exposes mcp_docs2MB indexing through2s client and weak Transport acceptance.
  FR-40 fixture now tiny direct index before daemon startup, bounded Protocol
  fallback plus same-client positive control. Focused green0.66s; doubled-guard
  probe old assertions pass/new fail by expected Transport diagnostic. Sources
  restored byte-for-byte; deadlines and production behavior unchanged.
  Corrected frame case passes full lean. That run then has only latency failure
  (RRF71.98/RRF+rerank91.00ms vs64.21/67.91); isolated gate still red73.15/69.87.
  No neighbor-contention cause established; no gate/slack/baseline/CI skip added.
  Diagnostic remainder/doctests/combo lint pass;701non-gate functional passes,
  6ignored. Local red performance evidence retained, not called full green.
  Observer6/fmt/actionlint/diff pass. Full compatibility qualification on GitHub
  pending run42629812000 via isolated ref3b901eb (only ci.yml driver differs;
  same application/test/job blobs). New workflow dispatch404until registration.
  Four native PR jobs and final independent review remain close-out gates.
  Ruling: fresh C11 review — Spec PASS (implementation/local-functional scope),
  Quality APPROVED; findings none. Local latency remains red; diagnostic
  functional passes are not a green full lean run. Full SC-14 requires pending
  GitHub compatibility and four native PR checks plus final independent review.
  No main/environment publication.

## 2026-11-13 — C12: watcher assertion reader (#144)

Task C12: complete (implementation/local verification; reviews/native pending).
Required Linux run43424811833 attempt1 на CF7b head8ff8658 упал в прежнем
stale_full_recovery_preserves_sql_until_retry: helper пытался открыть writer,
LockBusy. Детерминированный новый regression удерживает настоящий writer при
вызове того же helper: RED LockBusy; ReadIndex::open -> GREEN1committed/0missing.
Ruling: observer не должен получать writer/repair state. Не заявляем устранение
неустановленной причины transient удержания lock исходного CI; production code,
assertions, retry policy и native coverage не менялись. Нет sleeps/ignore/threshold.
Validation: full11watch units; full watcher/config_runtime/index_incremental suites;
lean11watch, full/lean all-target Clippy/fmt/diff green. Свежие task/final reviews и
новый required native run с inventory audit остаются delivery gates PR142.
Fresh C12 task review: Spec compliance PASS, Quality APPROVED; замечаний/deferred
minors нет. Final490unit+10consumer tests включают итоговый with_writer fixture;
initial writer не переоткрывается в regression. Final lean/lints, combined fresh
whole-branch review и required native inventory — следующие delivery gates.

C12 combined whole-branch final review: converged, Spec PASS / Quality APPROVED,
без замечаний/minors. Final with_writer fixture: full490unit+10consumer GREEN;
lean11watch GREEN; release watcher regression GREEN; refreshed full/lean all-target
Clippy/fmt/diff GREEN. Required native final-head checks/inventory pending.

C12 delivery/SC-15: PR142 squash bbf650d, native run43427786037 attempt1 —
все4required checks GREEN; Linux1373+2static, macOS1369, Windows1355 passed,
0fail/18прежних ignores/OS. Audit относительно PR140 сохранил весь inventory и
выполнение всех14добавленных CF7b/C12 tests. Reviewed/tested/squash tree совпали.
Task C12: complete; #144closed. Исходный transient lock holder по-прежнему unknown.

## 2026-11-13 — C13: release-compatible lease assertions (#143)

Task C13: planned; FR-42/SC-16, c13-plan.md. Actual nightly43413584035 and local
release no-run compile RED E0599 at all six callers across three integration
targets. Debug-only production probe remains unchanged. User authorized the
autonomous queue/PR/merge; no additional approval gate is required for this fix.

C13 Ruling: accept plan-review Important finding — the admitted hybrid_jobs
control reused a filled cache and accepted an untouched u64::MAX sentinel.
Strengthen to exact 4, record sensitivity RED with shared fixture, then use a
fresh indexed fixture with the same corpus/policy. This is a narrow test-validity
repair within FR-42; production leases, thresholds, model keys and TTLs unchanged.

C13 local evidence (base3b347320): current-base release no-run RED exit101 at all
six E0599 sites; stronger admission assertion on the old shared fixture RED
exit101, observed u64::MAX versus expected4. Fresh admitted fixture and readonly
helper GREEN: cli-full affected debug22/22 and actual optimized release22/22,
0fail/0ignored. Two added helper cases cover missing-file/source/no-creation and
quoted-model isolation/expired stored row/unchanged SQL rows+data_version with a
live WAL owner. All original test names retained; no production/profile/crate/
threshold/TTL edits. Evidence: /workspace/scratch/agent-b/143/commands.md and logs.
Scoped plan rereview PASS/APPROVED; implementation/final reviews, remaining local
checks, integrated full release and native CI/inventory still pending. No C13
completion claim from these affected-target results.

C13 remaining local checks GREEN: lean optimized release helper2/2 and admitted
control1/1; cli-full all-target Clippy -D warnings; final fmt --check/diff-check.
No Cargo process left after these checks. Local affected implementation evidence
is ready for fresh review; full cli-full release is deferred to the controller
after #141 integration/SDK build, followed by final reviews/native CI/inventory.
Task C13 remains open until those delivery gates are evidenced.


C13 local close-out: complete (implementation/local verification; delivery pending).
Full actual cli-full release checkpoint27c80a4/base0c6d707:1384passed/0failed/
18existingignored,86targets,2916.987s including cold LTO compilation. Raw final
summary per target reconciles with observer JSON; both SDK native tests and both
new SQLite observers actually passed.409recorded source hashes matched.
After A146 rebase, actual release affected22 +vector_sync_context7 =29/0/0;
Clippy/fmt GREEN. Final A148 base6826aaf/source73d3486 all-release-tests typecheck,
all-target cli-full Clippy and fmt exit0. All4C13 Rust files remain byte-identical
to the full runtime checkpoint; final411source manifest matches.
Ruling: full release runtime belongs to the recorded earlier checkpoint, not to
final head. A146/A148 changed other production consumers; targeted combined release,
final all-release typecheck and independent final/native integration gates retain
that distinction. No profile/cfg/assertion/baseline changes or test removals.
Fresh C13 task review: Spec PASS / Quality APPROVED, no findings/minors. Whole-diff
final review and final-head docs/linux/macos/windows plus inventory audit remain
delivery gates before issue143 closure/normal squash merge. No completion claim for
those pending gates. Evidence: /workspace/scratch/agent-b/143/task-review.md and
full-release-observation/ (raw+JSON), final-source-sha256.json.

Task C14: complete (2026-12-03). Classify the tree checked out for PR/push in
the required docs job. Native jobs skip only on a positive documentation-only
result. Git regression cases cover multiple commits, mixed changes, deletions
during renames, missing bases and exact root filenames.
Ruling: use the built-in Git diff and Python standard library. Keep a shallow
checkout and run all native jobs if the previous tree is unavailable.
Fresh review approved the workflow and classifier. The C14 task index entry
addresses its minor documentation finding.

Task C15: complete (2026-12-03, #219/#220). The default and configured
retention tests check the exact newest IDs after each distinct, successful
Sync. With a 49-row store and a 50-row expectation, the old test passed and
the corrected test failed as soon as the first receipt was prematurely pruned.
The Windows failure was an explicit retirement refusal between successive calls.

The Windows pagination fixture failed while indexing 1001 files through the
blocking client. A local 1 ms indexing-client read timeout reproduced the
same failure before pagination. With the CLI preparing the fixture, both pages
passed with that control still in place. The control was removed for delivery.
Linux cli-full passed 16 lifecycle and 11 MCP docs tests and focused Clippy.

Ruling: keep daemon, timeout and retention policies unchanged. Exercise the
public pagination limit with the full corpus and a bound client.
Fresh review: share the existing child guard to reap the daemon on assertion
failure, and require the last page to include an explicit null cursor.

Task C17: complete (2026-12-23, implementation and local checks). Windows uses
the two Cargo target groups measured in C16. The unsplit control failed the
selector tests. All 23 Python checks passed with the split. Cargo metadata
yielded 4 + 92 distinct enabled targets in each phase. A small Rust 1.100.0
fixture ran eight tests including a doctest. Injected integration and doctest
failures both propagated exit 101. Actionlint passed. The status check accepted
success and rejected failure, cancellation, skip and an empty result.
Ruling: keep Cargo, use line tables for Windows tests only and retain the four
protected check names. Verify PR diagnostics against the full Windows inventory
and review both changes and required checks before merge.

Task C17: complete (2026-12-23, Windows scheduling adjustment). In
[three attempts](https://github.com/punkhomov/docsbase-memory-mcp/actions/runs/51395025850)
the remaining shard hit IPC timeouts in config_runtime twice and then in
error_surface. The core shard passed, and the required windows status failed
as intended. Both inventories together matched all 2,016 reference cases.
Ruling: limit libtest to two concurrent cases on remaining to reduce possible
competition between daemons. The cause of the delays is unproven. Preserve
tests, application defaults and timeouts. Two scheduling assertions failed
before the adjustment. All 23 Python checks and the Cargo fixture passed
afterwards. Native verification still applies to the updated commit.

Task C18: complete (2026-12-31, локальная проверка). В [контрольном запуске](https://github.com/punkhomov/docsbase-memory-mcp/actions/runs/52949732055/job/163936293135)
GitHub отменил задание macOS после 15 минут без исполнителя. Остальные
проверки прошли. До правки условие запускало macOS на PR и push с изменениями
кода. После правки локальная проверка семи сценариев прошла. Остальные
условия и содержимое `release.yml` сохранились.
Ruling: владелец одобрил ручной запуск macOS и снятие требования `macos`
для слияния. При доставке сверить статусы PR и защиту `main` через API.

Task C19: complete (2027-01-01, FR-48, SC-22, локальная проверка).
На Windows истекли две секунды при
[`index_project`](https://github.com/punkhomov/docsbase-memory-mcp/actions/runs/52982010551/job/164043523275)
и при [открытии проекта](https://github.com/punkhomov/docsbase-memory-mcp/actions/runs/52989545387/job/164068660287).
Тестовый сервер IPC отвечал на один `index_project` через 2,5 с.
С `CI=true` старый клиент упал через 2 с, новый получил ожидаемый ID.
Задержка удалена после проверки. Постоянный тест проверяет выбор политики
в отдельных процессах с разными значениями `CI` и `GITHUB_ACTIONS`.

Ruling: минимальная защита от зависания в CI составляет пять минут.
Проверки самих таймаутов, бюджета поиска и скорости очистки сохранены.
Лимиты приложения и заданий не менялись. Точка синхронизации фоновой сборки ANN
получила пять минут и локально, поскольку её используют и интеграционные
тесты вне `cfg(test)`.

Проверки на Linux прошли. В полном прогоне 2054 теста, в десяти наборах
со стандартными фичами Cargo 157. Без признаков CI прошли 67 тестов
`config_runtime` и `error_surface`. Проверены форматирование, Clippy
для Linux и целевой платформы Windows GNU, 87 тестов Node и Web,
7 сценариев Chromium, 23 проверки Python и локальные артефакты CLI,
Web и npm. Для слияния требуются ревью и проверки PR.

Task C19: complete (2027-01-01, FR-48, SC-22, исправления после ревью).

Ruling: все пять замечаний Important приняты. Минимальное время ожидания
в CI применяется и внутри тестового клиента Node, HTTP-сервера примера,
транспорта Rust, операций индексации и захвата файлов. Проверка параллельного
поиска теперь требует, чтобы исходная попытка дождалась освобождения
после второго ответа, а первый запрос сообщил о смене конфигурации.

[На Windows](https://github.com/punkhomov/docsbase-memory-mcp/actions/runs/53150606593/job/164588765989)
при проверке восстановления наблюдателя закрылся канал. На Linux воспроизвели
обрыв, задержав запрос статуса на 3,7 с. Тестовый демон с трёхсекундным
пределом простоя завершился с кодом 0. С увеличенным пределом процесс
остался активным и проверка прошла. Временную задержку убрали. Проверки
автоматического выключения сохраняют свои интервалы.

Локально прошли модульные тесты Rust, `hybrid_async`, форматирование и Clippy
для Linux и Windows GNU. В обоих режимах прошли 71 тест клиента Node и
15 тестов HTTP-примера.

Task C19: complete (2027-01-01, FR-48, SC-22, финальное ревью).

Ruling: приняты четыре замечания Important. Общие тестовые настройки
охватывают срок запроса поиска, попытку обращения к провайдеру и
ожидание места в очереди управления. Их фактические значения проверяются
при запуске тестового демона. Для проверки остановки срок принятой
операции тоже учитывает режим CI. Явные сроки, которые проверяет сам
сценарий, сохраняются.

Исправили запуск профиля Website, который отвергал `--grace-ms`.
Теперь только тесты общего профиля передают этот параметр. Все 19 тестов
`server_profile` прошли с переменными CI и без них. Проверки удержания
запроса у провайдера, обновления каталога, состояния очереди и завершения
работы демона прошли с настройками CI.
