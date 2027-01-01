# CI testing design

## Delta 2026-11-08 — C1

Use a Python standard-library command observer, not a replacement Cargo runner.
Each current test selection has three explicit workflow steps. They share the
same Cargo parameters and target directory; `--no-run --timings` prepares test
binaries, `-- --list` inventories them, and the original command executes them.
Doctests may compile in inventory/execution. Tests may still launch nested builds.

`target/ci-observations/<suite>/<phase>.log` retains merged stdout/stderr;
the adjacent JSON contains provenance, command status and parsed observations.
A periodic heartbeat records wall time and the last output line. Until a command
finishes its state remains `running`, with no invented exit status. Parser output
is diagnostic; it never determines whether a test succeeded. The subprocess exit
code does. Missing executables fail with 127.

Stable Cargo/libtest text supplies target identity, test inventory names and
target-level result counts/durations. Individual-test durations and fixture time
are unavailable from this output. Keep original logs so parsing is auditable.
Do not dump environment variables: only named public build/Actions settings.

Reset diagnostic directories after cache restore, so stale reports cannot be
published as current observations. Artifacts upload with `always()` from each
Rust job, with job/run-attempt-specific names. Logs are flushed while the command runs; cancellation or job timeout can
still prevent upload. Cache metadata describes the cache action's result, not
proof that all compilation was warm or cold.

No new crate or Python package. Keep existing job names, triggers, suite selectors,
timeouts, release checks and search-quality policy. Future deltas cover test
correctness, routing, nextest and measured build reuse separately.

## Delta 2026-11-09 — C2/C3

C2 separates input validation from recall/scale fixtures. Both invalid-query
tests build two nonzero vectors in two dimensions and verify a valid query
before the invalid case. The mismatch test covers shorter and longer inputs.
Large recall/persistence fixtures remain unchanged. Exact-scan ID membership
uses a `HashSet`; approximate result length, corpus, thresholds and sample counts
retain their current meaning.

### C3 selection revision — 2026-11-09

Use Cargo's `[[test]] name = "perf_budget", test = false`. Ordinary Cargo test
selection includes all other current/future default targets and doctests; the
existing nightly `--test perf_budget -- --test-threads=1` explicitly opts in.
This replaces the initially planned metadata selector and retains Cargo's own
default selection for every other current/future target kind.

MSRV probes showed `--all-targets` also omits this opt-in target, even when
combined with `--test`. Therefore Linux PR CI and nightly have a separate
`cargo clippy --features cli-full --test perf_budget -- -D warnings` command.
It reuses compilation outputs in the same job. The performance test file is
Linux-only; other native functional checks are unchanged. Six formerly ignored
debug entries become opt-in; no functional execution or performance budget is
removed. Real inventories, explicit performance execution and lint checks prove
the partition. Production code/dependencies remain unchanged.

## Delta 2026-11-09 — C4

The install fixture uses the standard `Output` Debug format already used by
its index helper. A failed process with empty stderr must still show its exit
status and stdout. This is diagnostic-only; preserve the real subprocess,
failure assertion and ETXTBSY-only retry. The observed macOS termination cause
is unknown because the old message discarded its status.

## Delta 2026-11-09 — C5

Return the existing refresh worker's JoinHandle from the private method; callers
explicitly drop it to preserve detached execution. Its private generic helper
accepts a FnOnce warm operation, with DenseCache::warm used in production.
Config resolution, database open, dense snapshot and both real cleanup calls
stay on the same path. No global spy or public test configuration.

Small fixtures open Shared before registering/indexing the project, avoiding
unrelated watcher activity. Policy tests keep real DB/config/vector/cleanup
work, observe warm through per-test channels, and wait for worker completion
under a real watchdog. A positive channel gate establishes ordering and releases
on parent drop. Error tests exercise real directory and disk cleanup with a
small per-instance disk limit; they do not allocate gigabytes or sleep for mtimes.

A separate real-build test indexes ANN_MIN_VECTORS-1 uniquely headed sections
in one Markdown file, verifies exact fallback, appends a section and refreshes
at ANN_MIN_VECTORS. Stored counts are asserted. READY and ann_snapshot are
passive observations, so the waiting path cannot create a false positive build.
Well-spread normalized fake vectors avoid incidental degenerate geometry.

## Delta 2026-11-09 — C6

Use one shared project helper for both corpora. Each fixed-size unique document
creates one chunk; verify document/chunk counts and distinct hashes rather than
assuming a file count is a vector count. Main search retains 600 distinct paths
and dimension64; the 20-document project remains below the fetch clamp. Keep
roots alive through searches and declare the cache before DB handles.

Keep the existing real build gate and persisted ANN read-path counter. An
independent DenseCache with AnnPolicy::Disabled supplies the exact path oracle
for gated search and insufficient-candidate fallback; approximate ANN output
is not required to equal exact output. Existing large recall tests own those
quality thresholds. Check ten published results and repeatability as before,
plus explicit insufficient-candidate diagnostics and exact fallback results.

Temporary timing probes are local verification evidence, not permanent test
instrumentation or CI performance gates. Controlled mutations validate the
oracles, then restore source byte-for-byte. No workflow or production edits.

## Delta 2026-11-09 — C7

Thread a per-call `FnMut(Duration)` wait function through the config-lock
implementation and private model-write boundary. Production passes
`std::thread::sleep`, retaining the current retry policy and real fd-lock guard.
This mirrors the existing watcher retry seam without fake process-global time.
The lock component owns retry values; the model test only observes contention.

A holds the real lock before publishing. B's first failed lock attempt calls
its local wait observer, acknowledges contention and waits on a channel. A
publishes while retaining the lock, exits the critical section, then releases
B's wait gate. B must acquire and read the new state. Independent literal TOML
expectations check both complete stages plus unrelated fields/ranking; the
project write test also exercises the ordinary entry with its real default wait.
The shared environment guard protects ambient data-dir lookup without adding
data-dir overrides. Gate sender drop unblocks a failing child; watchdogs and
completion observation bound waits before joining.

Lock-policy tests supply an explicit fixture lock directory, keep real held
OS locks and record delays. They test exhaustion without invoking the operation,
release/reacquire, and release during a retry; no real backoff is consumed.
The original sleep test writes A before delaying B, so a pre-lock read may
already see A and incorrectly pass. Record that blind spot as test weakness,
not a newly demonstrated production defect. Watcher/backoff work is deferred.

## Delta 2026-11-09 — C8

Keep watcher production code untouched. The existing consumer records terminal
failed batches in sync_jobs with project id, finished state, error and per-path
warnings. The integration test reads those rows after a captured job-id cursor,
canonicalizes warning paths, and accumulates acknowledgements across batches.
A fresh post-downgrade Markdown path disambiguates new work from pre-existing
README events; the original README edit remains part of the scenario.

A healthy edit first changes committed chunk text/generation and the client
search result. Snapshot document ids/hashes, chunks and generation only after
that progress is observed. With the schema downgraded, wait for correlated
rebuild refusals and check invariants during the wait and after completion.
A fresh read-only index view verifies old healthy content remains searchable
and the stale-edit term is absent. Public search must still give the rebuild
hint. Polling is passive and watchdog-bounded, preserving actual OS notify,
debounce and schema admission semantics; no fixed quiet period or global clock.

C8 healthy readiness permits the documented temporary rebuild marker during
commit recovery, as existing MCP watcher tests do; unexpected errors still fail,
and successful committed data plus search remain mandatory.


## Delta 2026-11-09 — C9

The public post_with_retry delegates to one private generic helper with local
FnMut(Duration) sleep and FnMut()->Duration jitter callbacks. The existing loop
and numeric policy are unchanged; production passes thread::sleep and the
existing time-derived jitter. No dynamic clock object or public client options.

A scripted Send+Sync transport owns a FIFO of results and an ordered event log
behind per-fixture mutexes. Every POST checks literal URL, headers and body;
unexpected GET/extra requests fail. Timing callbacks append jitter/sleep events
and consume explicit jitter samples. Literal traces check that waits occur
between requests, including mixed failure types and header overrides, and that
success/nonretryable/final failures do not request another wait or jitter.
HTTP and transport exhaustion have distinct final failures; the transport error
retains its underlying source. No elapsed-time assertion or real sleep is used
by policy tests. Existing4s backoff cap is preserved, not made reachable by
inventing a configurable attempt budget.

Client integrations retain the public default entry and recorded responses:
one503-success case consumes actual production backoff, while the429 case
asserts only client retry/result behavior and is named accordingly. Remove two
redundant slow exhaustion integrations after adding stronger policy units.
Record the old test's false positive and controlled new-test mutation results;
this is test sensitivity work, not a demonstrated runtime retry defect.


## Delta 2026-11-09 — C10

Keep artifact as a Cargo-native opt-in Linux integration target. Its tests
resolve the existing target-dir/x86_64-unknown-linux-gnu/release/docsbase path
and consume it without building. No implicit host-binary fallback or new env
variable. Document the explicit locked release-static prerequisite; an existing
file can be stale, so workflows always run Cargo successfully before checks.
Cargo's normal incremental freshness is authoritative, not mtimes or an ad-hoc
manifest. Full CLI uses the unchanged alias and offline capability smoke.

Remove ensure_release_binary's child Cargo invocation. Check a regular file,
read four ELF magic bytes without loading the whole artifact, then retain the
ldd dependency filter and40MiB size check. ldd must produce diagnostics and exit
0or1 (GNU static binaries may exit1). A supplied non-ELF must not pass merely
because ldd says "not a dynamic executable". This validation matters once the
build/check boundaries are separate; the old real build already supplied ELF.

In required Linux, observe `static-artifact-build/prepare` for the locked static
build with Cargo timings. A separate `static-artifact` suite records checker
no-run/inventory/execute, and a smoke invokes that static CLI. Keep all reports
under the existing always-uploaded observations directory. Ordinary functional
commands remain unchanged, now omitting only this opt-in target, including the
lean compatibility duplication. Nightly explicitly builds/checks/smokes static
before the remaining release suite; release reuses its existing successful
build and packaged capability smoke. No new jobs or scheduling changes.

Explicit opt-in Clippy covers artifact in Linux and nightly; all-targets alone
is insufficient as established by C3. Preserve normal Cargo discovery and
future integration tests. Native inventories verify only artifact routing
changes; required Linux still executes its two assertions exactly once.


## Delta 2026-11-09 — C11

Keep ci.yml's four shipped-profile jobs verbatim and remove only linux-hybrid
and linux-local. Add the former default dependency boundary as a cheap Linux
step after diagnostics initialization. Write plain cargo tree output to a file
before grep; shell errexit then preserves producer errors. Reject an empty
file, then the original blacklist. The old conditional pipeline could print
success after a failed producer. Always-upload preserves its graph/diagnostics.

A standalone feature-compatibility.yml runs one Ubuntu job weekly/manual with
no new-commits gate. Copy all13 expensive Cargo/observer steps unchanged, remote
then local/powerset/lean/combo; shared target-dir/cache permits normal Cargo reuse.
Keep suite names hybrid-remote/hybrid-local/lean and one diagnostics upload.
There is no optional-job stub on PRs, no performance/live rerouting, and no
continue-on-error. The60minute orchestration cap is the sum of the former two
30minute jobs; it changes no test budget. Weekly/manual source support accepts
post-merge detection of feature-off errors; shipped cli-full stays pre-merge.

New workflows may need default-branch registration before GitHub permits a
manual branch dispatch. Validate the exact consolidated commands locally and
native PR jobs normally; attempt dispatch and preserve any platform limitation.
Do not write a workflow to main or bypass human merge. If managed-cloud local
latency is outside the unchanged budget, an isolated verification ref may mirror
the candidate job byte-for-byte into registered ci.yml for a manual GitHub run.
Keep the delivery branch intact; prove identical application/test/job blobs and
record the driver ref separately. Once merged, manual --ref checks can validate
a feature-sensitive PR before merging it.


### C11 scope revision — framing fixture from local verification

The first lean run times out in index_project before the framing assertion.
Keep this as failed evidence. Initialize a real project/index with two tiny
files through CLI while no daemon listens; then replace the indexed control
file before starting the daemon/watcher. Access events are ignored by the
existing watcher, so get_doc reads the actual large file without enqueuing its
indexing. Generate enough escaped bytes to exceed MAX_FRAME_BYTES and set the
fixture raw cap equal to its size. No index membership/ignore policy change.

Require the existing server's bounded Protocol fallback and reuse that client
for a small successful get_doc. The old text-only assertion also accepted the
client's Transport overflow from an oversized wire response. A temporary doubled
server guard demonstrates old assertions passing/new assertions failing after
isolating fixture setup; restore production source before final verification.
Only this test changes; no new daemon seam, production behavior, timeouts or
retry. Native/compatibility inventories keep identical case names/counts.


### C11 verification revision — local latency is retained as red evidence

The corrected framing case passes in the full lean run. That run then fails
only the Linux latency assertion: RRF71.98ms/RRF+rerank91.00ms versus unchanged
64.21/67.91ms limits. A focused unchanged gate also fails (73.15/69.87ms), so
neighbor-test contention is not established. Do not isolate/rewrite the gate,
raise slack or change baseline from this evidence. Complete remaining local
functional cases diagnostically, record the local red gate, and require a full
unchanged compatibility flow on a standard GitHub Ubuntu runner before close-out.
A temporary ref using registered ci.yml can execute the exact new job before
its own filename is registered on main; compare source/job blobs explicitly.


## Delta 2026-11-11 — Local Web distribution

The local Web specification supersedes the earlier 40 MiB executable ceiling.
Static linking and artifact routing checks remain; executable, embedded bundle
and compressed distribution sizes are measured without a replacement ceiling.
The official `cli-full` profile includes `web`; lean Cargo defaults remain lean.

## Delta 2026-11-13 — C12: observer без writer

Env::assert_search_count открывает existing ReadIndex::open. Он читает committed
Tantivy snapshot, не создаёт writer и не восстанавливает index перед проверкой.
Детерминированный test удерживает IndexHandle writer при двух hit assertions.
Production IndexHandle/lifecycle не меняются; transient-lock root cause не заявлен.

## Delta 2026-11-13 — C13: test-owned vector lease observer

Три integration targets явно подключают tests/support/vector_leases.rs.
Helper открывает existing VECTOR_DB_FILE через rusqlite READ_ONLY и выполняет
parameterized COUNT(*) по model_id. Он считает все сохранённые строки, как
прежний debug-only helper, без нового expiry filter. Ошибки открытия/query
сохраняют source и контекст в Error::Internal; неверный count не маскируется.
SQLite управляет locking; raw File для DB не открывается (#133). Отдельный
VectorCache для наблюдения не создаётся: это исключает incidental eviction.
Production helper/ownership/leases/API и dependency graph не меняются.
Отклонены cfg skips, debug_assertions в release и расширение публичного API:
они скрывают regression либо добавляют ненужный production surface.

### C13 design amendment — admitted control validity

Проверка admitted control в hybrid_jobs получает отдельный fresh indexed fixture
с теми же corpus/model/policy. Старый shared fixture уже полностью embedded:
callback не вызывается, а u64::MAX sentinel ошибочно проходит прежнее `> 0`.
Точный expected count 4 требует реального наблюдения при fake Embedder execution.
Сначала sensitivity RED с stronger assertion и старым fixture, затем fresh fixture
GREEN. Остальные counts 0/1/2/4, model independence, TTL/failure cleanup неизменны.

## Delta 2026-12-23 — C17. Распределение целей Cargo на Windows

Матрица `windows-tests` запускает два независимых задания. На каждой фазе
`windows_tests.py` читает цели единственного пакета из Cargo metadata.
`core` получает библиотеку и интеграционные тесты `ann_e2e`, `ann_recall`,
`install`. В `remaining` попадают остальные цели с `test=true`, включая новые.
Примеры для проверки компиляции собираются отдельно. Rustdoc получает
отдельную команду без селекторов целей при перечислении и запуске.
Пустая часть или неподдерживаемый тип тестовой цели завершают шаг ошибкой.

Каждая машина использует прежний observer и загружает свой архив с номером
попытки. Общий кеш зависимостей записывает только `remaining`. Матрица с
`fail-fast: false` сохраняет диагностику второй части при сбое первой.
При нативном запуске `always()` позволяет обязательному заданию `windows`
проверить результат матрицы даже после сбоя. Принимается только `success`.

Уточнение C17 от 2026-12-23. Только при исполнении обычных тестов на
`remaining` libtest получает `--test-threads=2`. Это ограничивает число
одновременно запущенных тестов с собственными демонами на одной машине.
Параллелизм внутри теста, таймауты IPC, подготовка и doctests сохраняются.

## Delta 2026-12-31 — C18. Условие запуска macOS

В `ci.yml` задание `macos` зависит от `docs` и запускается только по
`workflow_dispatch`, если запуск не отменён. GitHub проверяет условие до
выделения машины. Пропуск проверки в PR может отложить обнаружение ошибки
на Mac. Ручной запуск сохраняет полный набор тестов и показывает сбои.
В защите ветки меняется только список обязательных проверок. Привязка
оставшихся проверок к GitHub Actions сохраняется.

## Delta 2027-01-01 — C19. Защита от зависаний

Тестовые функции Rust, Node и Python выбирают максимум из локального
предела и пяти минут, когда `CI` или `GITHUB_ACTIONS` равно `1` или
`true` без учёта регистра. При обычном запуске сохраняется локальный
предел. Опрос прекращается при достижении цели. Пауза между пробами
не определяет допустимую длительность операции.

`tests/support/daemon_client.rs` один раз в процессе разрешает настройки
блокирующего клиента через источник в памяти. `Client::try_connect_with_settings`
применяет их до обмена сообщениями, включая ожидание занятого канала
Windows, чтение и запись. Пробы готовности завершаются при подключении.
Ошибка настройки соединения завершает тест. Файлы конфигурации демона
и клиентские настройки проверяемого CLI остаются независимыми.

При проверке самих таймаутов важен порядок событий. Например, отказ
SQLite при нулевом ожидании блокировки должен наступить раньше штатных
30 секунд. Такие проверки и бюджеты нагрузки не используют общий минимум
для измеряемого интервала. Внешняя защита теста может быть длиннее.

При ожидании события учитываем и внутренние ограничения тестовых клиентов
и серверов. Для общего демона без активной сессии запросы к реестру
не сбрасывают таймер простоя. Если тест сам останавливает процесс,
передаём ему `--grace-ms` с общим минимумом в CI. Сценарии автоматического
завершения сохраняют явный интервал. В тесте параллельного поиска проверяем,
что первый запрос оставался у провайдера до завершения второго и получил
ожидаемую ошибку смены конфигурации.
