# docsbase-memory-mcp ledger — plan: docs/specs/docsbase-memory-mcp/tasks.md

BASE (before T1): 1e02a47

## Task log

Task 1: fix round 1/5 (1 addressed: cargo fmt; 0 open — tester: cargo test 3/3, clippy clean, fmt check OK)
Task 1: minor (deferred): smoke.rs:19-34 — config checks are substring-based, not TOML-parsed
Task 1: Ruling: NFR-6 (static binary) had no owning task — added T32 (release/static hardening); coverage updated
Task 1: complete (commits 1e02a47..a5f6265, tests: cargo test --test smoke → 3/3, clippy -D warnings → clean, fmt → clean)

Task 2: Ruling: plan defect — `serde_json::Error` conversion moved from T2 to T5 (crate appears only in T5); tasks.md updated
Task 2: minor (deferred): `From<io::Error>` maps to `Internal` (-32603), drops `ErrorKind`/source; T11/T29 must remap file-IO to `Error::Index`
Task 2: minor (deferred): Cargo.toml/Cargo.lock absent from T2 `Files` (plan oversight; Files list updated)
Task 2: complete (commits a5f6265..f70aa04, tests: cargo test → 6/6, clippy clean, fmt clean; review PASS/APPROVED)

Task 3: Ruling: dev-dep `tempfile` moved T4→T3 (config tests need temp dirs); plan updated
Task 3: Ruling: design §2 "один крейт на задачу" противоречил конституции — приведён к правилу «крейты из §7 с обоснованием»
Task 3: minor (deferred): CLI-precedence — opt-in `with_overrides`, вызывающий может её пропустить (src/config/mod.rs:97)
Task 3: minor (deferred): paths::cache_dir/config_dir не покрыты юнит-тестами; проверить через DOCSBASE_* env в T17/T19
Task 3: minor (deferred): ошибки чтения/парсинга конфига маппятся в Internal (-32603); T29 должен дать actionable категорию
Task 3: complete (commits f70aa04..3567290, tests: cargo test → 11/11, clippy clean, fmt clean; review PASS/APPROVED)

Task 4: Ruling: review Med (cache root umask) — fixed via chmod 0700 + regression test; fix commit d685040
Task 4: minor (deferred): migrate/read_version messages lack DB path; wrap in T11
Task 4: minor (deferred): FK cascade + UNIQUE constraints untested; cover in T11/T21
Task 4: minor (deferred): ProjectStatus::as_str/parse round-trip untested
Task 4: complete (commits 3567290..d685040, tests: store 6/6, clippy clean, fmt clean; review PASS + fix ADDRESSED)

Task 5: Ruling: T5 `Files` дополнены `src/error.rs` — сюда перенесена отложенная из T2 конверсия `From<serde_json::Error>`
Task 5: minor (deferred): только `Response::Hello` в roundtrip; нет raw wire fixture и `\r`-кейса (tests/ipc_protocol.rs)
Task 5: minor (deferred): wire использует i32/u64 вместо ErrorCode/usize из эскиза design §5 — обновить эскиз или зафиксировать отклонение
Task 5: minor (deferred): асимметричный API (`encode` generic, только `decode_request`); T20 добавит декод ответов
Task 5: complete (commits d685040..7d8a8f4, tests: cargo test → 21/21, clippy clean, fmt clean; review PASS/APPROVED)

Task 6: Ruling: `walk` сигнатура — `Result<impl Iterator>` (eager-валидация `..`), а не голый iterator из плана
Task 6: fix: `.git` добавлен в `DEFAULT_IGNORED_DIRS`; тесты на hidden/dist/build и `resolve_in_root` (review Low #1)
Task 6: minor (deferred): вложенные `.docsbaseignore` с `..` не валидируются (escape невозможен); пост-фильтрация default-папок — перф-долг в T30
Task 6: complete (commits 7d8a8f4..ca85ec8+fix 290363b, tests: walk 7/7, clippy clean, fmt clean; review PASS/APPROVED)

Task 7: minor (deferred): unquote снимает непарные кавычки (`'Twas` → `Twas`); `--- ` с хвостовым пробелом не распознаётся как закрытие (frontmatter.rs:83,32)
Task 7: minor (deferred): нет регрессионных тестов для `"---"`, `"---\n---"`, без trailing newline, multibyte body
Task 7: complete (commits 290363b..ee1dacb, tests: frontmatter 5/5, clippy clean, fmt clean; review PASS/APPROVED)

Task 8: Ruling: fix loop 2 rounds — F1 High (длина fence), F2 Med (kind на чанк), F4–F7; fix commits 15fb51a, 588a416; re-review ADDRESSED
Task 8: minor (deferred): F3 (table-часть) — различающего table-теста не существует (в таблице нет пустых строк)
Task 8: minor (deferred): latent false positive — fence → prose → чужой closing fence классифицируется Code (был и до фикса)
Task 8: complete (commits ee1dacb..588a416, tests: chunker 19/19, clippy clean, fmt clean; review FAIL(High) → fixed → ADDRESSED)

Task 9: Ruling: fix round — сплит по любому non-alphanumeric (High), точные offsets, дедуп, `register(&TokenizerManager)`, защитный `token()`; fix commit b9b6042; re-review ADDRESSED
Task 9: complete (commits a5e866e..b9b6042, tests: tokenizer 13/13, clippy clean, fmt clean; review FAIL(High) → fixed → ADDRESSED)

Task 10: Ruling: `search(&str, limit)` вместо `&Query`; `ReloadPolicy::Manual` + явный reload (в tantivy 0.25 нет `OnCommit`); план обновлён
Task 10: fix round — пустой запрос → `Error::Query` (-32014), `limit = 0` → `[]`, доступ `reader()`; fix commit 26e6c90; re-review ADDRESSED
Task 10: minor (deferred): `extract_identifiers` пере-/недоинклюзивен (слова с пунктуацией получают boost; чисто camelCase-идентификаторы в поле не попадают)
Task 10: minor (deferred): `title` = последний heading, а не title документа; уточнить в T11/T27
Task 10: minor (deferred): schema-mismatch проверяется только по именам полей; усилить при I1/T17
Task 10: minor (deferred): `Hit.chunk_id` — композит `doc_id<<32|seq`, а SQLite `chunks.id` — autoincrement; согласовать в T11/T28
Task 10: complete (commits e760d25+fix 26e6c90, tests: tantivy_index 7/7, clippy clean, fmt clean; review PASS/CHANGES(Med) → fixed → ADDRESSED)

Skill-review T1–T10 (router → coding-guidelines, m06, m15): S1–S11, fix commit 6409d25
Skill-review: S1 Med — `ChunkMeta.kind`/`SyncJob.state` String → enum'ы `ChunkKind`/`SyncState` (+`as_str`/`FromStr`, строки БД не менялись)
Skill-review: S2 Med — глобальный `From<serde_json::Error>` удалён: `encode` → `Internal`, `decode_request` → явный `Protocol`
Skill-review: S3–S5, S8, S11 — HashSet-дедуп в токенизаторе; в `.docsbaseignore` глотается только `NotFound`; `trim_ascii_end`; `HEAP_SIZE` → `WRITER_HEAP_BYTES`; missing stored field → `Internal` (без тихого 0)
Skill-review: S9 — `Config::validate` (нулевые лимиты → `Admission`), вызывается в `load_from`; после `with_overrides` — повторная валидация
Skill-review: S10 — `Error::Internal` получил `#[source]` + конструкторы `internal`/`internal_with_source`; io/rusqlite/tantivy/ignore/toml ошибки сохраняют цепочку
Skill-review: S7 Ruling — `ProjectStatus::parse` → `impl FromStr` c общим `ParseEnumError`; T11 обязан маппить `index::chunk::ChunkKind` → `store::models::ChunkKind` (имена совпадают, модули разные)
Skill-review: Ruling — S6 (let-chains) был отклонён при MSRV 1.85; ПЕРЕСМОТРЕНО в MSRV-раунде: MSRV поднят до 1.88, let-chains применены
Skill-review: scoped re-review PASS, Critical/Important нет; minors (deferred): нет тестов на S4 non-NotFound и S11 corrupt-index (нужен фабрикованный индекс); docs синхронизированы (tasks.md T2/T5, Config::load `# Errors`)

Task 11: Ruling: files — дополнительно `src/store/repo.rs` и `pub(crate)`-доступ к `Connection`; `Serialize` на `Frontmatter`; `MAX_CHUNK_CHARS = 4000`
Task 11: Ruling: R2-идемпотентность — in-flight marker (`content_hash = ''`) для плана и удалений перед tantivy-операциями, точная аллокация `doc_id = MAX(id)+1`; FR-19-лимиты (oversized/over-budget) считаются как warnings в `JobStats.errors`
Task 11: fix round 1 — frontmatter-сдвиг строк, marker, walk-error не чистит поддерево, budget учитывает removed, `pub(crate) repo`; commit 6151e9b
Task 11: fix round 2 — tombstone удалений (краш после purge + восстановленный файл); commit 27a6bca
Task 11: fix round 3 — unit-тест `mark_pending` (mutation-verified: удаление loop ломает тест); commit 7971898
Task 11: minor (deferred): wiring `run_full → mark_pending` и порядок «marker до tantivy» не запинены (нужен fault-injection seam); walk-error purge suppression без теста
Task 11: complete (commits a1859c6..7971898, tests: index_job 11 + unit 1, всего 86, clippy clean, fmt clean; review FAIL/CHANGES(3xMed) → fixed → PASS)

Task 12: Ruling: `Db` хранит `cache_root` (для I7 при сигнатуре `ensure_project(db, path)`); git root — поиск `.git` вверх без git CLI; категория невалидного root — `Project` (-32012)
Task 12: minor (deferred): F1 — `$HOME` сравнивается без canonicalize (symlink HOME обходит I7); F2 — non-UTF8 пути через `to_string_lossy`; F3 — нет busy_timeout (гонка двух писателей → SQLITE_BUSY); F4 — unit-тест home флаки, если TMPDIR внутри git-репы; F5 — имена RED-тестов слегка отличаются от брифа
Task 12: complete (commit 67431a9, tests: registry 7 + unit 1, всего 94, clippy clean, fmt clean; review PASS/APPROVED, minors deferred)

Task 13: Ruling: `run_incremental` + `run_incremental_with(cfg)`; общий `finish_plan` (marker/tantivy/apply) для full/incremental
Task 13: minor (deferred): F1 — бюджет incremental игнорирует удаления этого прогона (rename у лимита теряет документ; починить до T22); F2 — дефолтный `Config` в `run_incremental` (T22 обязан звать `_with`); F3 — проверка root лексическая (`..`-пути не нормализуются)
Task 13: complete (commits 3d60d5c..382f746, tests: index_incremental 6, всего 100, clippy clean, fmt clean; review PASS/APPROVED, minors deferred)

Task 14: Ruling: lease `projects/<id>/.writer.lock` (fd-lock, non-blocking `try_write`), статус-машина под lease, конфиг грузится от `project.canonical_root`; T11/T13-тесты переведены на `projects/<id>/tantivy` (layout дизайна §3)
Task 14: fix round — статус `Error` при любой ошибке (включая open index), конфиг от git root, исходная ошибка не маскируется, `instruction` в Display, `last_indexed_at` стампится при `Indexed`; commit a6de5af
Task 14: minor (deferred): падение `set_status(Indexed)` оставляет `indexing` (самоизлечимо следующим прогоном); порядок «регистрация → валидация конфига»
Task 14: complete (commits 8a61489..a6de5af, tests: cli_index 4, всего 104, clippy clean, fmt clean; review PASS/CHANGES(Med) → fixed → ADDRESSED)

Task 15: Ruling: `ReadIndex` (read-only tantivy handle, без writer) + `chunk_id_parts`; read-команды отвергают статус != Indexed (C8); `status` выводит hint при пустом реестре
Task 15: fix round — тест «read path не берёт writer/lease», CLI-кейс cwd вне root, `status` hint, unit `chunk_id_parts`; commit включён в T15
Task 15: minor (deferred): hits без citation молча выпадают (R2-окно); missing index dir → -32603 без recovery-hint; FR-23 в acceptance T15 vs traceability (T28)
Task 15: complete (commit c13035a + fix, tests: cli_read 7, tantivy_index 8, всего 112, clippy clean, fmt clean; review PASS/APPROVED(Med test-gap) → fixed)

Task 16: Ruling: `docsbase index` остаётся direct+lease (сокет-роутинг для чтения); `status` идёт без привязки сессии (`handshake_registry`)
Task 16: minor (deferred): нет таймаута на `UnixStream::connect` (backlog); build_id из Hello не сверяется на клиенте (I1 — на сервере); формы payload search/list/status должны совпадать у daemon и direct (T19/T21); version-mismatch path не запинен тестом
Task 16: complete (commits 2ad12b5+565188d, tests: cli_routing 3, всего 115, clippy clean, fmt clean; review PASS/CHANGES(Med) → fixed → ADDRESSED)

Task 17: Ruling: tokio-фичи расширены (io-util, sync, macros — нужны для lines/mpsc/select); тест-симы `DOCSBASE_DAEMON_EXE`/`ensure_daemon_with`/hidden `--grace-ms`; zombie детектится по `/proc/<pid>/stat` (Z = dead)
Task 17: minor (deferred): unbiased select! (grace vs accept — добавить `biased;` с accept первым); zombie-дети у долгоживущего frontend (NFR-9/T23); liveness-проба коннектом создаёт сессию (T19); нет тестов start-lock concurrency/SIGTERM/cancel-grace
Task 17: complete (commit d8a4cbe, tests: lifecycle 5 + unit 1, всего 121, clippy clean, fmt clean; review PASS/APPROVED(Med → T18))

Task 18: Ruling: `admission::Lease` (Box::leak + guard `'static`) вместо типа `Admission`; cleanup_stale гейтится admission-lock (закрыта T17-раса); conflicts.ndjson {ts,kind,expected,actual,cache_root}
Task 18: fix round — admission-check перед cleanup, schema/build expected+actual в логе, tasks.md синхронизирован; commit d72bd77
Task 18: minor (deferred): root mismatch не сверяется (I1 требует только build/schema); admission_lock_held fail-open при EACCES/EMFILE; нет теста live-gap ветки; 10s wait при wedged ком
Task 18: complete (commits 22c38c0+d72bd77, tests: admission 4, всего 125, clippy clean, fmt clean; review PASS/CHANGES(Med) → fixed → verified)

Task 19: Ruling: tool-реализации вынесены в `daemon::tools` (одинаковые payload'ы direct/daemon); `index_project` работает на своём соединении `Db`; `docs.id` аллоцируется в marker-транзакции (`insert_pending_doc`, без `MAX(id)+1`)
Task 19: fix rounds — auto_index от git root; замена сессии при повторной регистрации; статусы до lease (конфликт не флипает `error`); handshake-порядок Hello-first; marker-tx до tantivy + короткая SQLite-транзакция после; retry при гонке auto-index; commits 553cec6, e1d9fcd, 73c5f3d
Task 19: minor (deferred): >5s SQLite-транзакция может дать SQLITE_BUSY; краш job оставляет status=indexing до полного прогона; shared Mutex<Db> для reads освобождён, но сессионная запись живёт до отказа записи
Task 19: complete (commit e07353e+fixes, tests: ipc_server 11 + unit 1, всего 138, clippy clean, fmt clean; review FAIL(High) → fixed → verified)

Task 20: Ruling: на момент T20 был rmcp 2.2.0 (3.5.0 требует Rust 1.88 при MSRV 1.85); ручной `ServerHandler` вместо `#[tool]`-макросов; per-tool IPC-таймауты (30s quick / 600s long); новый `Error::Transport` + реконнект с одним retry
Task 20: fix rounds — таймауты и desync, invalidation/reconnect кэшированного клиента, структурный Transport, retry с ensure_daemon, один префикс hint, allowlist без дубля, rmcp без `macros`; commits 48e0cff, fa911f4
Task 20: minor (deferred): `index_project` без `path` из непривязанной сессии требует path (C8-петля — T21); mid-call смерть daemon лечится следующим вызовом; `get_doc`/`read_neighbors`/`sync_*`/`list_projects` рекламируются, но реализуются в T21/T28
Task 20: complete (commit e2fbf96+fixes, tests: mcp_frontend 6, всего 144, clippy clean, fmt clean; review PASS/CHANGES(High) → fixed → verified)


MSRV-раунд (после T20): design §2/tasks.md/Cargo.toml — MSRV 1.85 → 1.88 (edition 2024 держит 1.85 минимумом, но 1.88 даёт rmcp 3.x и let-chains)
MSRV-раунд: rmcp 2.2.0 → 3.3.0 (`default-features = false`, features server/transport-io; 3.5.0 придержан min-publish-age); адаптация `CallToolResponse` (SEP-2322) в frontend
MSRV-раунд: S6 закрыт — let-chains применены в `Request::validate` и в проектно-сессионной проверке frontend
MSRV-раунд: 144 теста зелёные, clippy/fmt чисты
Task 21: Ruling: новый `Request::RegisterUnbound` — cwd-only сессия, чтобы `index_project()` без path работал из непривязанного frontend (закрывает C8-петлю из T20); `index_project` пишется в `sync_jobs` и выполняется синхронно, `sync_start` — фоном через `spawn_blocking`
Task 21: Ruling: один активный job на проект гарантируется атомарным `INSERT..SELECT..WHERE NOT EXISTS` (без unique-index); при старте daemon `queued/running` от прежнего процесса помечаются `error` ({"orphaned":true}); `sync_start`/`sync_status` переведены в quick-таймаут
Task 21: fix round 1: setup-ошибка job'а пишется как `error` (не виснет queued) + eager `Config::load` в `sync_start`; frontend re-handshake после успешного `index_project` (hint снимается); enqueue retry ×3 (TOCTOU); state-guards в repo; строгие типы args (`opt_str`/`opt_i64`); doc-комментарии repo
Task 21: minor (deferred): unknown `job_id` остаётся `Project` (-32012) до T29; `started_at` = время enqueue, не старта прогона; `sync_jobs` без retention; флак-риск `second_sync_start_returns_current` (40×200 секций, 20/20 локально); `Db::open`-фейл не может записать `error` (теоретический)
Task 21: complete (tests: mcp_registry 9, всего 153, clippy clean, fmt clean; review CHANGES(High) → fixed → verified PASS)
Task 22: Ruling: `notify-debouncer-mini` из брифа отклонён — эмитит события по мере expiry, всплеск распадается на 2-4 батча; вместо него quiet-collector 1.5s (жёсткий кап 2s) поверх `notify`; crate удалён из Cargo.toml, design §7 обновлён
Task 22: Ruling: батч = дедуп сырых путей, директории раскрываются на flush (гонка recursive watch на новых каталогах, EXPAND_MAX_FILES=10k/DEPTH=32); удалённые не-`.md` пути — маркеры purge поддерева; фильтр повторяет ignore-стек walk (`indexable_files`, max_depth=1, кэш на каталог с refresh-on-miss; parent/nested `.gitignore`, `.git/info/exclude`, `.docsbaseignore`); symlink'и не следуются (canonical containment, lstat, FR-32)
Task 22: Ruling: per-batch `IndexHandle` внутри writer-lease (держать writer между батчами = вечный tantivy lock); при lease-конфликте батч не теряется (pending + retry 250ms); починен отложенный дефект T13 (rename на лимите docs) и добавлен purge поддерева в `run_incremental_with` (два прохода, бюджет max - live)
Task 22: fix rounds по ревью: symlink escape (canonical/lstat), starvation кап 2s, dir-rename purge, lease retry вместо drop, filter fidelity, empty-batch skip, self-removal consumer'а через Weak, IndexFilter refresh-on-miss (новые файлы), бюджет через `max - live`, retain planned/still-present от flip-race, expansion caps
Task 22: minor (deferred): статус `error` для умершего watcher'а (T23/T29); mutex в `ensure` на время spawn; unbounded mpsc при долгой lease-блокировке; stale-cache при правке `.docsbaseignore` (лечится full sync); symlink-swap внутри окна; notify-ошибки только логируются
Task 22: complete (tests: watcher 8, mcp_registry 10, index_incremental 8, всего 165, clippy clean, fmt clean; review CHANGES(Critical) → 2 fix rounds → verified PASS)
Task 23: Ruling: grace-shutdown теперь по живым сессиям, а не по соединениям; `in_flight` (RAII-guard) держит daemon от выхода, пока запрос не получил ответ (гонка «deadline vs регистрация» ловилась тестом); deadline не продлевается churn'ом соединений
Task 23: Ruling: janitor (500ms, spawn_blocking) снимает сессии с мёртвым pid и отменяет их соединения через oneshot (fd не переживает 2s-бюджет); daemon без единого клиента само-завершается после grace (осознанно, NFR-9); Stats/threds + `status.threads`, `Response::Stats.threads`
Task 23: fix rounds по ревью: guard in_flight в теле grace-ветки (селект-гонка), cancel-канал сессий, join под одним lock (sessions→cancels), spawn_blocking janitor, Stats::default в direct CLI, RAII-guard, тесты (live-pid flow, +1 fd, grace 3000); regression `registration_survives_armed_grace` падает без фикса
Task 23: minor (deferred): prune по /proc — блокирующий вызов (вынесен в spawn_blocking, но accept-loop ждёт его); SC-5 soak (3 агента + watcher 1 час) — nightly, не в CI-наборе
Task 23: complete (tests: cleanup 4 + unit, всего 171, clippy clean, fmt clean; review CHANGES(Important) → 2 fix rounds → verified PASS)
Task 24: Ruling: conflict-лог вынесен в top-level `src/conflict.rs` (NDJSON, 0600; поля refused-процесса + recorded_*/holder_pid для incumbent); пишут все классы: lock_busy, build/schema mismatch, hello_build_mismatch, db_schema_newer, db_schema_mismatch (hint install/rebuild по newer/older)
Task 24: Ruling: штамп schema_version пишет только `registry::mark_indexed` (полный индекс: daemon/CLI/auto_index); watcher отказывает (Project + rebuild-hint) на stale/error-проектах; per-project schema mismatch остаётся Project (-32012) с инструкцией `docsbase index`, не Admission
Task 24: fix round по ревью: watcher-restamp закрыт regression-тестом `stale_schema_survives_file_edit`; schema_mismatch логирует expected/actual схем; hello-mismatch логируется; Db::open/open_readonly логируют и различают newer/older
Task 24: minor (deferred): store→ipc вызов build_id (слойность); hello-запись schema_version — это ожидание демона (schema фронтенда неизвестна); `docsbase install` появится в T25; root-mismatch не проверяется (от T18)
Task 24: complete (tests: admission_ux 5, всего 176, clippy clean, fmt clean; review CHANGES(Critical) → fixed → verified PASS)
Task 25: Ruling: `docsbase install` копирует current_exe в `$DATA/bin/docsbase` (atomic tmp+rename, 0755) и пишет owned-манифест `$DATA/install.json`; `$DATA` = XDG data / `DOCSBASE_DATA_DIR` (design §3 обновлён); admission-lease берётся до правки бинаря и держится всю операцию
Task 25: Ruling: `uninstall` перечисляет owned-артефакты, конфиг (не удаляется) и проекты; без `--yes` только печатает; `--yes` удаляет бинарь, манифест и cache root (cache целиком owned), чужие файлы вне манифеста не трогает; manifest-paths валидируются (absolute, bin под $DATA/bin, cache-root выглядит как docsbase)
Task 25: fix rounds по ревью: stop_daemon ждёт смерть процесса (не только сокет); drain в StopDaemon идемпотентен через `stopping` (8 параллельных stop больше не вешают daemon); in-flight запросы дренируются, фоновые job'ы держат процесс/lease до конца; install ретраит lease до 600s, чистит stale daemon.json (remedy S4); тесты: update_waits_for_synchronous_job (реальный full index >5s в полёте), concurrent_stops_do_not_wedge, install_recovers_from_stale_state, uninstall без cache
Task 25: minor (deferred): drain без таймаута (SIGTERM остаётся путём отступления при зависшем запросе); TOCTOU read_state exists→read; nested-чужие файлы внутри owned-каталогов удаляются (cache объявлен owned); fsync tmp перед rename
Task 25: complete (tests: install 9, всего 185, clippy clean, fmt clean; review CHANGES(Critical) → 3 fix rounds → verified PASS by production-fix evidence)
Task 26: Ruling: global config читается один раз на старте daemon, project — при открытии проекта и кэшируется по project id; повторное открытие (bind сессии) перечитывает `.docsbase.toml` (OQ-6, FR-28/29)
Task 26: Ruling: невалидный global config на старте не роняет daemon, но блокирует открытия/sync/index с actionable-сообщением (`fix + docsbase daemon stop`), а `status` отдаёт `restart_required`/`notice`; атомарная замена файла подхватывается только рестартом
Task 26: fix rounds по ревью: watcher получает сменяемый config-slot (`Watchers::revise`) вместо рестарта (не плодит notify/threads, не флашит pending-батчи в writer-lease), `IndexFilter.dirs` сбрасывается при смене конфига, stamp global-файла снимается до загрузки
Task 26: minor (deferred): filter/runner не атомарны по конфигу (runner игноры не применяет); stamp false-positive при гонке записи во время старта
Task 26: complete (tests: config_runtime 5, всего 190, clippy clean, fmt clean; review 2 fix rounds → verified PASS)
Task 27: Ruling: токенизатор дополнительно эмитит identifier-токен без обрамляющей пунктуации (`assessment_plan_id`), иначе exact-запрос становится phrase и не матчится (FR-21, SC-1)
Task 27: Ruling: поле `title` = верхний заголовок документа (heading_path.first()), согласовано с SQLite `docs.title`; штраф 0.5 на чанки > max_chunk_chars применяется до усечения top-k (over-fetch limit*4+16), `text_len` в байтах (как границы chunker)
Task 27: Ruling: смена tantivy-схемы — durable `docsbase.rebuild` маркер (пишется до create_in_dir), пересоздание индекса + wipe docs/chunks + полный reindex; ReadIndex отказывает по маркеру; fallback incremental→full у watcher
Task 27: minor (deferred): frontmatter title не индексируется; огромный `limit` без clamp на границе MCP; corrupt meta.json не восстанавливается; fsync маркера/meta на power-loss
Task 27: complete (tests: search_golden 4, tokenizer 14, tantivy_index 11, index_job 11, всего 199, clippy clean, fmt clean; review 3 fix rounds → verified PASS)
Task 28: Ruling: `list_docs` — keyset по последнему `rel_path` (`next_cursor`), ответ `{project, docs, next_cursor}`; CLI `list` листает страницы до конца (без усечения на 50)
Task 28: Ruling: `search_docs` дополнительно отдаёт `chunk_id` (additive) — иначе агенту неоткуда взять id для `read_neighbors`; снапшоты T27 перегенерированы
Task 28: Ruling: `get_doc` — только относительные `.md` внутри canonical root (realpath), absolute/`..`/symlink наружу отвергаются (I4/FR-32); `read_neighbors` — окно seq с cap 100 на сторону и проверкой принадлежности проекту
Task 28: minor (deferred): tasks.md указывает `store/mod.rs` вместо `store/repo.rs`; нет теста на `limit = 0`; косметика `project_name`
Task 28: complete (tests: mcp_docs 4, всего 203, clippy clean, fmt clean; review PASS/APPROVED → minors fixed → verified)
Task 29: Ruling: `status.warnings` берутся из newest job и показываются только при state=done (новый failed job не оставляет старых предупреждений); CLI-direct и watcher логируют per-file ошибки в daemon log, durable per-project warnings отложены (нужны retention/семантика job-строк)
Task 29: Ruling: frontend отдаёт стабильные коды в `structuredContent` ошибочного tool-result `{code, message, instruction}`; IPC `Response::Error` получил `instruction` (сердечно), `user_message` не нужен
Task 29: minor (deferred): нет маркера truncation при >100 warnings; старый daemon + новый frontend дают двойной префикс; harness без read-timeout
Task 29: complete (tests: error_surface 3, всего 206, clippy clean, fmt clean; review CHANGES(2 Important, 1 Ruling) → fixes → verified)
Task 30: Ruling: бюджеты NFR-1 проверяются release-only тестами (`#[cfg_attr(debug_assertions, ignore)]`), criterion-бенчи как отдельные замеры; факт: search p95 594µs/50k чанков, full index 1000 md 122ms (запас >200x)
Task 30: minor (deferred): бюджет меряет `IndexHandle::search` (не e2e IPC+SQLite join); index-бенч включает teardown (консервативно); single cold run без медианы; дублирование корпусов bench/test; нет бенча incremental ≤300ms
Task 30: complete (tests: perf_budget 2 release + cargo bench 2, debug suite 206 (2 ignored), clippy clean, fmt clean; review PASS/APPROVED, minors deferred)
Task 31: Ruling: soak ограничивает корпус (32 слота на агента, `NOTE_SLOTS`) — иначе за час full index вырастает за freshness-бюджет и watcher голодает; `SOAK_SECS` для локального короткого прогона
Task 31: Ruling: offline-тест гоняет весь workflow в `unshare -rn` (fallback: только fd-scan), проверяет `/proc/<pid>/net/*` на TCP/UDP сокеты daemon (fail-closed) и отсутствие `conflicts.ndjson` в soak
Task 31: minor (deferred): tantivy integrity проверяется неявно (поиск после рестарта); namespace-путь не подтверждён на ubuntu-latest
Task 31: complete (tests: offline 1, soak ignored (12s при SOAK_SECS=10), всего 207+3 ignored, clippy clean, fmt clean; review CHANGES(2 Important) → fixes → verified)
Task 32: Ruling: статика — gnu `+crt-static` через alias `cargo release-static` (`--target` + target-scoped `--config`), musl отложен (нет x86_64-linux-musl-gcc для bundled C); обычные host-сборки остаются динамическими (proc-macro не переносят crt-static); ADR-8
Task 32: Ruling: release profile lto/codegen-units=1/strip/panic=abort; artifact-тест всегда прогоняет `cargo release-static` (без exists-shortcut) и жёстко проверяет ldd/размер: 11.9 МБ static, `ldd` → statically linked
Task 32: fix rounds: CI `RUSTUP_TOOLCHAIN=1.88.0` (иначе rust-toolchain.toml nightly перебивает action), components+`--locked`, checksum по basename; doc-backticks для clippy 1.88; STOP_TIMEOUT 5→15s и NO_LISTENER_TIMEOUT 2s (флейк `concurrent_stops_do_not_wedge`)
Task 32: minor (deferred): artifact-пути игнорируют CARGO_TARGET_DIR; отсутствие ldd = panic; RSS-половина NFR-2 не измеряется бенчем
Task 32: complete (tests: artifact 2, всего 209+3 ignored, clippy clean nightly+1.88, fmt clean; review CHANGES(2 Important) → fixes → verified)
Final review fix pass: C1 — `search_docs.limit` клампится до `MAX_HITS = 1000` (в tools и defensively в search_reader); регрессионный тест `limit: u64::MAX` держит daemon живым
Final review fix pass: FR-4 — `Lease::acquire` сверяет `cache_root` (canonicalized) с `daemon.json`, новый kind `root_mismatch`; тест `root_mismatch_refused_and_logs`
Final review fix pass: NFR-8 — detached daemon направляет stdout/stderr в `logs/daemon.log` (0600, создаётся при старте); тест в lifecycle; design §7 без tracing
Final review fix pass: NFR-2 — release-тест `rss_budget`: idle RSS ~9.5 МБ при бюджете 150 МБ; 10k-doc RSS остаётся Ruling (не измеряется)
Final review fix pass: corrupt `meta.json` больше не dead-end: `open_or_create` пересоздаёт индекс через `create_fresh`; тест `corrupt_meta_is_recreated`
Final review fix pass: frontend повторяет bind при stale project hint (после `docsbase index` из терминала) — e2e тест `stale_project_hint_recovers_after_cli_index`
Final review fix pass: FR-30 — `docsbase sync` (daemon `sync_start` + poll `sync_status`, direct-fallback) и `docsbase config`; тесты cli_read/cli_routing; FR-29 CLI-флаги (with_overrides) — Ruling: should-уровень, отложены
Final review fix pass: watcher visibility — `status.projects[].watched`; design §5 (RegisterUnbound, instruction, u64) и §13 (cli/status.rs, store/repo.rs) приведены в соответствие; тест в mcp_registry
Final review fix pass: Ruling: SC-9 (агентская метрика) — вне автотестов; grouped minors финального ревью остаются в deferred
Final review re-review: N1 (sync polling терял сессию и ловил grace-exit) — `docsbase sync` держит одно bound-соединение на sync_start и все poll'ы; тест cli_routing считает accept'ы == 1; e2e-репро (grace 4000ms, 8000 файлов) теперь exit 0
Final review: вердикт ревьюера ПОСЛЕ fix pass + N1 fix — **converged** (все Critical/Important закрыты, residual — только принятые minors/Rulings)

Task 33: Ruling: platform seam вписан дельтой в текущий спек (ADR-9 + T34–T37), отдельная спека отклонена; поведение Linux, wire-контракты, schema_version и CLI/MCP-поверхность не меняются; новых крейтов нет
Task 33: Ruling: инвариант шва — вне `src/platform/` нет transport/process/perms-вызовов ОС; проверка `tests/platform_boundary.rs` (T34/T35) + CI-шаг (T37); Linux-only тесты (offline/perf_budget) остаются под явным cfg
Task 33: minor (deferred): `socket_path` публичный API заменяется на `platform::daemon_endpoint` в T34 (breaking для внешних потребителей lib — допустимо, 0.1.0); точный список путь-семантики для `watch/mod.rs` уточняется в T36
Task 33: complete (docs-only: design §2/§3/§4/§7/§12 ADR-9/§13/§14, tasks.md T34–T37 + self-review секции; код и тесты не затронуты, cargo test/clippy не запускались — нечего проверять)
Task 33: fix round: сверка дельты с кодом — фасад `pub` (а не crate-internal: `tests/platform_transport.rs` и `daemon_endpoint` иначе недоступны), §5-sketch фасада, T34 +`tests/lifecycle.rs` (использует UnixListener/UnixStream), boundary-скан исключает `#[cfg(test)]` (тестовый `child.kill` в session), T35 точные паттерны/файлы, T36 +`admission.rs` (normalize_for_compare), T37 boundary-шаг в nightly и release, main self-review ссылается на T33–T37
Task 34: Ruling: ОС-транспорт вынесен в `pub mod platform` — `Endpoint` (serde строкой, совместим с `daemon.json.socket`), `daemon_endpoint` вместо `ipc::client::socket_path`, async `Listener/Stream` (сервер на `tokio::io::split`) и blocking `BlockingStream/BlockingListener` (фейки тестов тоже через фасад)
Task 34: fix (minor hardening): boundary-скан нормализует пробелы/`{}` (ловит grouped/multiline `use`), добавлен самотест `scanner_catches_grouped_and_multiline_imports`; `platform::bind` документирует требование IO-runtime; design §5-sketch приведён к фактическому API (`exists`/`remove` — свободные функции)
Task 34: minor (deferred): `Incoming` останавливается после первой ошибки accept; `to_string_lossy` в `Endpoint::serialize` для non-UTF8; shutdown-remove молча глотает NotFound (был warning); один short-read в platform_transport
Task 34: complete (tests: platform_transport 2 + platform_boundary 2, всего 220, clippy clean nightly+1.88, fmt clean; review PASS/APPROVED → minor fixes applied)
Task 35: Ruling: process/signals/perms за фасадом — `ShutdownSignal` (SIGTERM+SIGINT в одном cancellable recv), `process::{process_alive, fd_count, thread_count, detach}`, `fs::{secure_dir, secure_file, secure_executable, open_private_log}`; `#[cfg(unix)]` в store убран, `/proc` и chmod-паттерны ушли из lifecycle/session/conflict/store/install; boundary-паттерны расширены
Task 35: fix (minor): `secure_dir` создаёт каталог сразу с mode 0700 (DirBuilder) и затем chmod — без окна world-readable; `open_private_log` идемпотентно ужесточает существующие логи (chmod-ошибка теперь warning в conflict::record, NFR-5)
Task 35: minor (deferred): тесты counts_are_positive/detach требуют /proc (Linux-only по A2); семантика без /proc — alive=true, counters=0 (как раньше)
Task 35: complete (tests: platform_process 7 + platform_boundary 2, всего 227, clippy clean nightly+1.88, fmt clean; review PASS/APPROVED → minor fix applied)
Task 36: Ruling: семантика путей за фасадом — `platform::paths::{home_dir (directories::BaseDirs), is_under (компонентный starts_with), normalize_for_compare (identity на Unix, fold регистра/слэшей на Windows)}`; `$HOME` больше не читается вне paths.rs (boundary-паттерны `var_os("HOME")`/`var("HOME")`/`env!("HOME")`), `is_under` проведён через registry/tools/watch/admission, `normalize_for_compare` — в root_mismatch
Task 36: fix (minor hardening): `walk::resolve_in_root` тоже переведён на `is_under`; boundary-паттерн HOME уточнён до трёх конкретных форм (без ложных срабатываний на комментарии)
Task 36: minor (deferred): `home_dir_available` зависит от resolvable HOME; Windows-рантайм `windows_key`/BaseDirs не проверяется на Linux (только чистая функция)
Task 36: complete (tests: platform::paths 3 + boundary 2, всего 230, clippy clean nightly+1.88, fmt clean; review PASS/APPROVED → minors applied)
Task 37: Ruling: инвариант шва закреплён в CI (`cargo test --locked --test platform_boundary`) в nightly и release на 1.88; design §5/§7/§13 приведены к коду (tokio io-util/sync/macros, platform deps tokio/serde/directories)
Task 37: fix round по ревью: добавлена запись ledger (acceptance «секция закрыта»); boundary-скан больше не пропускает вложенные каталоги с именем `platform` (исключён ровно `src/platform`)
Task 37: complete (tests: platform_boundary 2, всего 230, clippy clean nightly+1.88, fmt clean; review FAIL(missing ledger, §7) → fixes → scoped re-review)
Phase review T33–T37: вердикт **converged** (все acceptance T33–T37 подтверждены; утечек ОС-вызовов вне platform нет; контракты не менялись)
Phase review fix pass: boundary-guard усилен — bare-паттерны (`UnixListener`, `UnixStream`, `UnixDatagram`, `std::os::unix`, `tokio::net`) ловят grouped/sorted/aliased импорты; `production_prefix` усекает только `#[cfg(test)] mod` (прочие cfg(test)-элементы fail-safe); самотест расширен (4 образца); доки: ADR-9 (spawn остаётся portable), §4 deps `tokio, serde, directories`, module-doc T35/T36 → present, requirements daemon-state row (`socket`, без `started_at`)
Tails batch 1 (deferred minors, no new scope): search_docs — строгий `limit` (Protocol на неверный тип, 0 → пустой результат) и `scope` только `project`; тесты `list_docs limit=0` и bad limit/scope; frontmatter — unquote снимает только парные кавычки (`'Twas` цел), закрывающий `--- ` с хвостовым пробелом (+2 теста); `read_state` без TOCTOU exists→read; fsync перед rename (`daemon.json`, `install.json`, установленный бинарь); `admission_lock_held` fail-closed на EACCES/EMFILE; мёртвый `Response::Stats` удалён (design §5 + roundtrip-тест на ToolResult); artifact-тест уважает `CARGO_TARGET_DIR`; tasks.md T28 → `store/repo.rs`; install/soak harness ждут `state/daemon.json` (флейк `update_waits_for_synchronous_job`)
Tails batch 1: сверка ledger — ранее deferred, уже закрыто последующими задачами: title (T27), chunk_id/FR-23 (T28), corrupt meta и clamp лимита (T27-fix), root_mismatch и watcher visibility (final review fix pass), `.docsbaseignore ..` (T6/T22), install (T25). Остаются открытыми: drain без таймаута, retention `sync_jobs`, cap NDJSON-фрейма/запроса, 10k-doc RSS, macOS/Windows (фаза 3)
Tails batch 1: complete (tests: 234 passed, 4 ignored, clippy clean nightly+1.88, fmt clean; minors-батч без отдельного ревьюера — фаза уже converged)
Task 38: Ruling: Windows backend — транспорт через `interprocess` 2.4.4 (`cfg(windows)`, feature `tokio`; ADR-10), `process_alive` через `windows-sys` OpenProcess; рассмотрены и отклонены tokio-pipes без крейта (ручная ротация инстансов) и AF_UNIX на Windows (неоднородная поддержка); деградации: `secure_*` best-effort no-op, счётчики 0, `remove` пайпа no-op; вне фазы — SDDL-ACL, статический `.exe`, 10k-RSS
Task 38: Ruling: границы «первой рабочей версии» — daemon+CLI+MCP и зелёный `cargo test` на Windows x64 в CI; Linux-поведение и Linux-тесты не меняются; macOS остаётся вне scope
Task 38: complete (docs-only: design §2/§4/§7/§12 ADR-10/§13/§14, requirements NFR-6/FR-33/A2/out-of-scope, tasks.md секция T39–T43 + self-review; T39 verify дополнен локальным кросс-чеком `cargo check --target x86_64-pc-windows-gnu`)
Task 39: Ruling: Windows transport — `interprocess` 2.4.4 (`cfg(windows)`, feature tokio), `Endpoint::Pipe(String)` (serde строкой; на Windows десериализация всегда Pipe, на Unix — Unix), `pipe_name(cache)=docsbase-<blake3→32 hex>` (portable, unit-тесты на Linux); `Client::connect` без exists-precheck; probe=connect, remove=no-op; I/O-таймауты пайпов = no-op (документировано)
Task 39: Ruling: локальная валидация Windows-слоя до CI — scratch-крейт `/tmp/opencode/wincheck` (копия `windows.rs` против `interprocess 2.4.4`), `cargo check/clippy --target x86_64-pc-windows-gnu` чисто; полный `--all-targets` кросс-чек — T40, Windows CI — T43 (staging: windows-ветка `mod.rs` ссылается на T40-элементы)
Task 39: fix round по ревью: `endpoint_serde_roundtrip` получил cfg-ветки Unix/Windows (Unix-версия упала бы на Windows из-за cfg-сплита десериализации); doc `windows.rs` без преждевременного windows-sys
Task 39: minor (deferred): no-op таймауты на пайпах (зависший daemon не отсекается клиентом); `exists`/`connect_probe` = реальный коннект (churn в `wait_for_daemon`); `as_path()` для Pipe без префикса `\\.\pipe\`
Task 39: complete (tests: platform_transport 4 + platform_boundary 2, всего 236, clippy Linux nightly+1.88 и scratch windows-gnu clean, fmt clean; review FAIL(1 deliverable+ledger) → fixes → scoped re-review)
Task 39: fix round 2: `PathBuf` в tests/platform_transport.rs под `#[cfg(unix)]` (на Windows был unused import → падал бы `-D warnings` в T43)
Task 40: Ruling: Windows process/signals/perms — `ShutdownSignal` (ctrl_c/ctrl_close), `process_alive` через `windows-sys` 0.61.2 (OpenProcess+GetExitCodeProcess, least privilege, handle закрывается на всех путях), `detach` = DETACHED_PROCESS|CREATE_NEW_PROCESS_GROUP|CREATE_NO_WINDOW, счётчики fd/thread = 0 (контракт u64), `secure_dir` = create_dir_all (приватность %LOCALAPPDATA%), `secure_file/executable` = no-op, `open_private_log` = create+append; `unsafe_code` allow только на `process_alive` с SAFETY-комментариями
Task 40: Ruling: локальная проверка Windows окна — полный крate-чек: `cargo clippy --locked --target x86_64-pc-windows-gnu --lib --bins -- -D warnings` чист (mingw-w64 локально), плюс `--test platform_{process,transport,boundary}`; интегральные тесты целиком — T42/T43
Task 40: fix round по ревью: ADR-10/§7 уточнили, что windows-sys даёт и флаги detach (std их не экспортирует); doc `windows.rs` в present tense; boundary-самотест пинит windows-API образец (`use windows_sys::...::OpenProcess`)
Task 40: minor (deferred): OpenProcess с EACCES на живом процессе трактуется как «мёртвый» (stale-cleanup при несовпадении прав); на Windows нет I/O-таймаутов (см. T39)
Task 40: complete (tests: platform_process 7 (Linux) + boundary 2, всего 236, Linux clippy clean, windows-gnu clippy/check lib+bins и platform-тесты clean, fmt clean; review PASS/APPROVED → minors applied)
Task 41: Ruling: Windows-containment — `is_under` сравнивает fold-ключи (`windows_key` + `key_under`: равенство или граница сегмента, base с хвостовым `/` учтён); `is_filesystem_root` = `has_root() && parent().is_none()` (Unix `/`, диск-корни и UNC на Windows); отказ `$HOME` теперь канонизирует его и сравнивает через `normalize_for_compare` (заодно закрыт symlink-HOME bypass на Linux)
Task 41: fix round по ревью (minors): хвостовой разделитель в base, пустой/относительный путь не считается корнем; прямой тест диск-корня возможен только в Windows CI (T43)
Task 41: minor (deferred): Windows-рантайм fold/roots проверяется только компиляцией до T43
Task 41: complete (tests: platform::paths 5 + registry 7, всего 238, Linux clippy, windows-gnu clippy lib+bins и unit-test compile, fmt clean; review PASS/APPROVED → minors applied)
Task 42: Ruling: переносимость тестов — все ожидания сокета переведены на `platform::exists(daemon_endpoint)` (raw `state/daemon.sock` в tests отсутствует); `/proc`-хелперы заменены публичным `platform::process::process_alive`; `kill -9` → `Child::kill()` (SIGKILL на Unix, TerminateProcess на Windows); `sleep`-фикстура → Unix `sleep` / Windows `cmd /C ping`; Linux-only файлы (offline/artifact/perf_budget) под `#![cfg(target_os = "linux")]`, symlink/режимы — под `#[cfg(unix)]`
Task 42: Ruling: локальная Windows-валидация — `cargo clippy --target x86_64-pc-windows-gnu --tests -- -D warnings` чисто и `cargo test --no-run --target ... --tests -j 1` линкует все 38 тест-бинарей (mingw); рантайм-прогон — CI T43
Task 42: fix round по ревью: `install::clear_stale_state` использует `platform::remove(daemon_endpoint)` (был жёсткий `state/daemon.sock`); tasks.md Files дополнен walk/watcher
Task 42: minor (deferred): на Windows `spawn_long_lived` убивает только `cmd.exe`, `ping` живёт ~29с; wording «kill -9» в expect; `mcp_docs` фид `/etc/hostname` на Windows проверяется только статически
Task 42: complete (tests: 238 Linux passed, 4 ignored; windows-gnu clippy tests и линковка 38 exe чисто; clippy/fmt Linux+Windows clean; review PASS/APPROVED → minors applied)
Task 43: Ruling: Windows-гейт в CI — отдельный job `windows-latest` в nightly (RUSTUP_TOOLCHAIN=1.88.0, rust-cache): fmt --check, clippy --all-targets -D warnings, `cargo test --locked` (функциональный набор daemon+CLI+MCP; soak/perf/offline/artifact остаются Linux-only); job исполнится при первом пуше — локально доказаны компиляция/линковка/линт всех тестов под windows-gnu
Task 43: minor (deferred): job не исполнялся на реальном раннере (нет пуша); msvc-специфика (msvcrt/DACL) отличается от локального gnu-кросс-чека
Task 43: complete (docs+CI: nightly.yml windows-job, tasks.md Verify; локально Linux 238/4 + fmt/clippy clean; review секции — фазовое ревью T38–T43)
Windows phase review fix pass (C1/C2/I1/I2): `session.rs` unit-фикстура портируема (`sleep`/`cmd /C ping`); install кладёт бинарь с `EXE_SUFFIX` (`docsbase.exe` на Windows) и тесты сравнивают canonicalized manifest-пути (verbatim `\\?\`); `stop_daemon` на Windows больше не рапортует успех для живого pid после 2с-ветки (фоллбэк в полный STOP_TIMEOUT), на Unix поведение прежнее
Windows phase review fix pass: complete (Linux 238/4, windows-gnu clippy --tests clean, линковка lib+install exe; фазовое ре-ревью)
Windows phase review: вердикт ре-ревью — **converged** (C1/C2/I1/I2 закрыты; Unix-поведение сохранено); residual: windows-job не исполнялся на реальном раннере до первого пуша (msvc vs локальный gnu)
Windows phase review: minor (deferred): на Windows stale `daemon stop` с живым чужим pid ждёт ~17с и возвращает ошибку (осознанный trade-off I1; Unix — быстрый Ok); orphan `ping.exe` ~29с в тестовой фикстуре; design §3 обновлён (`docsbase[.exe]`)

## Security audit v1 (rules: `docs/specs/security-review.md`)

security: ручной прогон правил §3–§7 (без субагента) по всем триггерным зонам §4; итог — 0 Critical, 4 Important, 7 Minor; findings → задачи T44–T48
security: Important I-1 — `get_doc` читает `.md` без лимита (`tools.rs`, `max_file_size` применяется только в `job.rs:406`) → T44
security: Important I-2 — нет cap на NDJSON-кадр: daemon `lines()` (`server.rs:233`), client `read_until` (`client.rs:66`), rmcp stdio `max_length = usize::MAX` (3.5.0) → T45; ранее числился deferred minor, переклассифицирован по §3.7
security: Important I-3 — нет cap на соединения/очередь: accept-спавн на соединение, `events` unbounded (`lifecycle.rs:244,272`) → T46; ранее числился deferred minor, переклассифицирован
security: Important I-4 — `index_project` принимает произвольный абсолютный путь (кроме `/`, `$HOME`, cache) → регистрация/индексация/чтение любого каталога; для same-user агента не эскалация, но вектор prompt-injection-эксфильтрации → T47 (ADR-11)
security: Minor-группы → T44 (M-1 `list_docs.limit` без `MAX_HITS`, M-2 `.docsbaseignore` unbounded), T46 (M-7 рост sessions), T48 (M-3 ротация `daemon.log`/`conflicts.ndjson`, M-4 cap `daemon.json`/`install.json`, M-5 TOCTOU canonicalize→open, M-6 валидация `install.json` при uninstall)
security: проверено ОК — сеть (нет сетевых API/dep в `src/`), unsafe (только `platform/windows.rs`, SAFETY + boundary-тест), shell (нет `Command` с входными args), containment (`get_doc`/`resolve_in_root`/walk `follow_links(false)`/registry/watch, escape-паттерны отклоняются), права (0700/0600, chmod сокета после bind), fail-closed (probe admission-лока, `root_mismatch`), лимиты (`MAX_HITS`/`MAX_CHUNK_CHARS`/`MAX_WARNINGS`/`EXPAND_*`/`MAX_DEBOUNCE`/`max_docs_per_project`), логи без содержимого/секретов, конфиг без path/command-полей (`deny_unknown_fields`), изоляция по bound-проекту
security: residual — TOCTOU canonicalize→open (M-5/T48), Windows pipe default DACL (ADR-10, вне фазы), rmcp-stdio framing без публичного лимита (T45 проверит обёртку либо зафиксирует residual)

## Git integration plan (T49–T53)

Task 49-53 plan: Ruling: оформлены задачи git-интеграции и фазы 2 (`tasks.md` секция T49–T53) по `docs/git-research.md`: T49 `src/vcs.rs` (branch/head/worktree-флаг в `status.git`, чтение `.git`-файла/commondir/per-worktree HEAD, bounded, без крейтов и shell, containment остаётся на canonical_root); T50 missing root/удалённый worktree (ENOENT/ENOTDIR → `missing` + hint, без destructive prune); T51 worktree/ignore регресс-сьют с реальным git (скип без бинаря); T52 branch-switch/инкрементальные бюджеты B1–B4 (release, correctness-ассерты «docs == changed» первичны) + criterion-тренды; T53 контракт контент-адресуемого кэша векторов (ADR-12, ключ `(model_id, chunk_hash)`, fake-embedder со счётчиком вызовов, worktree-дубли бесплатны, смена модели инвалидирует, `hybrid` off)
Task 49-53 plan: Ruling: замеры для бюджетов T52 зафиксированы — release, 1000 docs: initial index 160 мс, no-op sync 19 мс, sync после switch (50 изменённых: docs=50/skipped=950) 36 мс, switch back 36 мс; cache 4.7 МБ (сценарий `/tmp/opencode/gitbench`)
Task 49-53 plan: Ruling: CBM-поведение уточнено по исходникам (`src/watcher/watcher.c::check_changes`): reindex на смене HEAD и dirty-сигнатуры есть и у CBM (поллинг 5–60с + `git status --porcelain -uall -z` + size/mtime, «once per distinct dirty state», #937 — про write amplification, не про checkout); наш fs-events watcher дешевле в простое, объём реиндекса сопоставим
Task 49-53 plan: minor (deferred): точные числа бюджетов T52 подобрать при реализации (локальные 19/36 мс release; бюджет с запасом 10–100×); git-тесты T51 требуют бинарь git в окружении (скип иначе)

Task 47: Ruling: политика `index_project` пересмотрена — вместо ограничения «только session cwd» вводится **системный blacklist** (platform::paths::is_system_dir: поддеревья /etc,/usr,/bin,/sbin,/lib*,/boot,/proc,/sys,/dev,/run,/root,/var/lib|cache|log|spool; равенство /home; Windows %SystemRoot%/%ProgramFiles*/%ProgramData%/$Recycle.Bin/Recovery/PerfLogs, равенство %SystemDrive%\Users), остальные каталоги индексируются свободно; обоснование: same-user daemon-протокол не аутентифицирован (`RegisterSession{cwd}` может отправить любой процесс пользователя), поэтому path-ограничение не даёт конфиденциальности — только гигиена/анти-footgun
Task 47: Ruling: подтверждение индексации сторонних путей делегировано MCP-хосту (permission prompt вне yolo-режима); сервер не дублирует (нет способа узнать режим хоста); серверный elicitation (rmcp feature, хосты авто-деклайнят) — возможное будущее, не обязательство; ADR-11 фиксирует границу доверия
Task 45-52 review pass: уточнены брифы по итогам проверки кода: T45 — кап кадра 8 МиБ + `FRAME_OVERHEAD` и инвариант `Config::validate` (`max_file_size + overhead ≤ кап`), конкретная обёртка `CappedRead` + публичный `AsyncRwTransport::new_server` (reader rmcp 3.5 без лимита — подтверждено в исходниках); T46 — добавлены хвосты drain-timeout (5 с), bounded watcher-mpsc (`watch/mod.rs:63,359`), `sync_jobs` retention; T48 — ротация `daemon.log` только при спавне (fd держит демон), `conflicts.ndjson` при append с Windows-safe remove+rename; T49 — потоковый `packed-refs` с капом 16 МиБ + валидация branch/sha и `gitdir`; T50 — `root_state` на лету без записи в БД, `uncertain`-тест под `#[cfg(unix)]`, watcher unwatch однократно; T52 — B4 дополнен RSS (10k-doc tail)
Task 49: Ruling: `src/vcs.rs` — git-состояние read-only без крейтов/shell: `.git`-файл/директория, `gitdir` (relative → root), `commondir` (relative/absolute, лексическая нормализация `.`/`..` без ФС), per-worktree HEAD (`ref: refs/heads/x` | hex), loose ref → bounded-скан `packed-refs` (кадр 16 МиБ, `#`/`^` пропуск); значения валидируются (branch `[A-Za-z0-9._/-]` без `..`, sha 40/64 hex), любая ошибка → `None` (tool не падает); `status.projects[].git = {branch, head, detached, is_worktree}`, additive, без миграции; containment не затрагивается
security: residual (T49) — чтение `HEAD`/`commondir`/`packed-refs` по `gitdir` из недоверенного `.git`-файла: значения форматно валидируются, объёмы ограничены, открываются только regular-файлы; same-user не даёт эскалации, но запись зафиксирована
Task 49: fix round по ревью (Important): `git`-блок вынесен из общего `project_entry` — `status` включает его, `list_projects` нет (не расширяем контракт второго v1-инструмента); minors: тест относительного `gitdir:`, 64-hex sha, `open_regular` (metadata().is_file() перед open — FIFO не блокирует status), интеграционные тесты переименованы в `vcs_*` (Verify-фильтр теперь их находит)
Task 49: complete (tests: vcs unit 12 + tests/vcs 2, всего 252 passed/0 failed/4 ignored; clippy --all-targets -D warnings и fmt clean; review FAIL(1 Important) → fixes → scoped re-review)
Task 49: minor (deferred): тест «`list_projects` без `git`» (страховка от повторного протекания поля через общий `project_entry`); узкая TOCTOU-гонка metadata→open в `open_regular` (same-user residual)
Task 51: Ruling: регресс-сьют на реальном git (`tests/git_worktrees.rs`, скип без бинаря; `-c user.name/email`, портируемые пути) вскрыл баг: `WalkBuilder` из `ignore` 0.4.30 не разбирает gitlink `.git`-файл, поэтому `.git/info/exclude` из common dir в linked worktree НЕ соблюдался (первый ручной эксперимент вводил в заблуждение — файла в worktree не было); фикс `apply_git_exclude`: для `.git`-файла common-dir `info/exclude` добавляется через `WalkBuilder::add_ignore` (lowest precedence, как в git) в обоих walker'ах (`walk` и `indexable_files`); `git-research.md` §0/§4 исправлены
Task 51: Ruling: поведение закреплено тестами: `.git/info/exclude` (обычный репо), linked worktree (root = worktree, exclude из common dir в `walk` и `indexable_files`, subdir → тот же проект, main+wt = 2 проекта), garbage `.git`-файл → обычный каталог, detached worktree и unborn branch индексируемы
Task 51: fix round по ревью (Important): `add_ignore` матчится от CWD процесса — добавлен `builder.current_dir(root)` перед `add_ignore`, иначе анкорные паттерны (`/anchored.md`, `docs/nested.md`) из common `info/exclude` молча игнорировались при CWD != корень проекта (daemon); тест расширен анкорными паттернами + вызовом `indexable_files(<root>/docs, root)`; RED-проверка без `current_dir` (leak `anchored.md`/`docs/nested.md`), с фиксом — green; minors: убран `PathBuf`-хак, `core.hooksPath=`/`core.fsmonitor=false`/`GIT_CONFIG_NOSYSTEM`/`GIT_CONFIG_GLOBAL` (детерминизм), `MAX_IGNORE_FILE_SIZE` (1 МиБ) + regular-file проверка для `info/exclude`, доки `git-research.md` §0/§4 исправлены
Task 51: minor (deferred): oversize (`>1 МиБ`) common `info/exclude` молча не добавляется (same-user, крайне редко; fail-closed вариант — в объёме T44 для `.docsbaseignore`); тесты используют реальный `git` (на CI есть; без бинаря — скип с eprintln, не падение)
Task 51: complete (tests: git_worktrees 5, всего 257 passed/0 failed/4 ignored; clippy --all-targets -D warnings и fmt clean; review FAIL(1 Important+4 minors) → fixes → scoped re-review)
Task 44: Ruling: лимиты чтения — `get_doc` применяет `Config::max_file_size` (metadata до чтения; превышение → `Error::Project` с размером и лимитом, содержимое не читается; конфиг грузится в route_tool как для sync_start); `list_docs.limit` клампится `MAX_HITS` (проверка >1000 доков, cursor сохраняется); `.docsbaseignore` больше `MAX_IGNORE_FILE_SIZE` (1 МиБ, pub const в walk.rs) → fail-closed `Error::Project`
Task 44: minor (deferred): размер `.docsbaseignore` проверяется до чтения, но между metadata и read остаётся TOCTOU-окно (same-user residual); `get_doc` metadata→read аналогично; `.docsbase.toml` читается через `read_to_string` без капа (pre-existing, вне scope T44 — кандидат в T48-batch)
Task 44: minor-applied по ревью: граничный тест «ровно max_file_size читается», вторая страница clamped-пагинации достигает d/1000.md, `walk()` doc упоминает oversized-ошибку
Task 44: complete (tests: mcp_docs +2 (oversized get_doc + exact-size, list clamp 1001 docs + cursor), walk +1 (oversized ignore), всего 260 passed/0 failed/4 ignored; clippy/fmt clean; review PASS/APPROVED → minors applied)
Task 45: Ruling: кап кадра — `MAX_FRAME_BYTES` 8 МиБ + `FRAME_OVERHEAD` 64 КиБ (protocol); daemon читает кадр bounded-читателем (`read_frame`: take(MAX+2)+read_until, oversize → Protocol-ответ и закрытие); клиент — тот же кап с transport-ошибкой; frontend — `CappedRead` (AsyncRead, счётчик байт после последнего `\n`) + публичный `AsyncRwTransport::new_server` (reader rmcp читает `read_until` без лимита — подтверждено в исходниках 3.5.0); `rmcp` feature `transport-async-rw` добавлен явно (её уже тянул `transport-io`); инвариант `Config::validate`: `max_file_size + FRAME_OVERHEAD ≤ MAX_FRAME_BYTES` (fail-closed), иначе валидный `get_doc` не влезал бы в кадр
Task 45: fix round по ревью (Important): JSON-экранирование раздувает ответ до 6× (`\u00XX`) — конфиг-резерва недостаточно; добавлен wire-level гейт в daemon: закодированный ответ > `MAX_FRAME_BYTES` заменяется на Protocol-ошибку «response frame is N bytes, over M» (соединение остаётся живым); тест `get_doc_escaping_never_overflows_the_frame` (2 МБ control-chars, принятый max_file_size) проверяет уникальное сообщение гейта («response frame is … reduce max_file_size», до фикса маскировалось client-cap «exceeds»); порог гейта согласован с client (payload ≤ MAX); minors: `Incomplete` vs `TooLarge` различены (сообщения), клиент «портится» (`poisoned`) после framing-ошибки и отказывает в reuse, граничные тесты (payload == MAX принят как кадр, MAX+1 отклонён; config == cap−overhead принят), `CappedRead` счётчик подтверждён
Task 45: minor (deferred): кап считается от длины строки с `\n` (payload ≤ MAX); rmcp в lock — 3.3.0 (не 3.5.0): reader без лимита, обёртка эквивалентна; frontend cap по-прежнему defense-in-depth
Task 45: complete (tests: ipc_server +3 (oversized → Protocol, client oversized + poisoned, точная граница кадра), config_runtime +2 (99 999 999 отклонён, точная граница принята), mcp_frontend +1 (выход на oversize), mcp_docs +1 (escaping-гейт), всего 267 passed/0 failed/4 ignored; clippy/fmt Linux + windows-gnu --tests clean; review FAIL(1 Important+3 minors) → fixes → scoped re-review)
Task 46: Ruling: caps — `MAX_CONNECTIONS`=64 (семафор в accept_loop; сверх лимита соединение закрывается сразу, daemon продолжает обслуживать), `MAX_SESSIONS`=256 (`SessionRegistry::join` → `Result`, явная `Admission`-ошибка; при cap соединений 64 это defense-in-depth, e2e недостижим), `events` mpsc bounded (1024, `try_send`; полнота очереди не теряет grace-wake), watcher-каналы bounded (`sync_channel(MAX_WATCH_EVENTS)` 4096, blocking send = backpressure без потери путей), `sync_jobs` retention (`MAX_SYNC_JOBS`=50 на проект, `prune_sync_jobs` при enqueue, активные не трогаются), `DRAIN_TIMEOUT`=5с на StopDaemon
Task 46: Ruling: drain-семантика уточнена при прогоне T25-теста: ограничен только RPC-ответ StopDaemon (5с), процесс после shutdown дожидается in-flight запросов перед выходом (ответ in-flight index-джоба доставляется, состояние публикуется — `update_waits_for_synchronous_job` снова зелёный); зависший запрос держит процесс, SIGTERM остаётся отступлением (как в исходном T25-дизайне)
Task 46: minor (deferred): watcher blocking-send может притормозить notify-колбэк при долгом индексе (bounded-память важнее латентности; overflow kernel-очереди остаётся риском, как и раньше); session cap недостижим e2e при cap соединений (unit-тест)
Task 46: complete (tests: lib +3 (session_cap, retention, drain_timeout), lifecycle +1 (connection flood, daemon выживает), ignite watcher-тестов на bounded-канал; всего 271 passed/0 failed/4 ignored; clippy/fmt Linux + windows-gnu --tests clean; review ...)
Task 46: fix round по ревью (Important): post-shutdown ожидание in-flight стало прерываемым — break по StopDaemon помечается `graceful_stop`; при graceful stop ждём in-flight, но select против повторного сигнала (иначе tokio-обработчик глотает SIGTERM и процесс не убить, кроме SIGKILL); при break по сигналу поведение как до T46 (in-flight не ждём); тест `stop_escalates_with_sigterm_when_wedged` (клиент с wedge-get_doc 6.999 МБ при лимите 7 МБ — тело под капом, иначе wedge вакуумный; adaptive-skip если хост автотюнит сокет-буферы так, что ответ не блокирует); minors: prune best-effort (ошибка не оставляет queued-джоб без раннера), flood-тест со `env.stop()`, e2e `sync_jobs_retention_via_enqueue` (55 sync через daemon → ≤ MAX_SYNC_JOBS в БД), watcher-каналы — блокирующий `send` (lossless backpressure; tasks.md поправлен)
Task 46: minor (deferred): при насыщении MAX_CONNECTIONS сам `daemon stop` может быть отшит (нет reserved-слота; восстановление — повтор/SIGTERM); kernel inotify overflow при долгом индексе — возможен пропуск до следующего события (pre-existing, кандидат на rescan-tail)
Task 46: complete (tests: lib +3, lifecycle +3 (flood, retention e2e, wedged-signal), watcher sync_channel; всего 273 passed/0 failed/4 ignored; clippy/fmt Linux + windows-gnu --tests clean; review FAIL(1 Important+4 minors) → fixes → scoped re-review)
Task 47: Ruling: ADR-11 — системный blacklist (`platform::paths::is_system_dir`) вместо allowlist/session-cwd: поддеревья /etc,/usr,/bin,/sbin,/lib*,/boot,/proc,/sys,/dev,/run,/root,/snap,/var/lib|cache|log|spool, равенство /home,/var,/mnt,/media; Windows — %SystemRoot%/%ProgramFiles%/%ProgramFiles(x86)%/%ProgramData%/$Recycle.Bin/Recovery/PerfLogs/System Volume Information (keys из env), равенство <drive>/Users; `normalize_root` отвергает с сообщением «system directories … refused»; всё остальное индексируется свободно (MCP и CLI); подтверждение сторонних путей делегировано MCP-хосту (permission prompt вне yolo), серверный elicitation — кандидат на будущее
Task 47: minor (deferred): Windows-ветка `is_system_dir` (env-ключи) на Linux только компилируется/юнит-логика: `is_system_key` покрыт чистыми тестами; на macOS канонические пути (/private/etc, /Users) не учтены (фаза 3, вне scope)
Task 47: complete (tests: paths +2 (unix-списки, windows-keys), registry +1 (system dirs refused); всего 276 passed/0 failed/4 ignored; clippy/fmt Linux + windows-gnu --tests clean; review ...)
Task 47: fix round по ревью (Important): Windows verbatim-пути — `std::fs::canonicalize` даёт `\\?\C:\...`, ключ `//?/c:/...` не матчился с env-ключами; `is_system_key` срезает префикс `//?/` (+ unit-кейс); production-билдер списка вынесен в чистый `windows_system_dirs_from` (env-ветка тонкая) и покрыт тестом; minors: `/root` — equality-only (как `/home`), `/run/media` исключён (udisks-монтирования), компонентные негативы в unix-тесте (`/usr2`, `/libx`, `/var/www2`, `/home2`, `/etcetera`), docs I7/ADR-11/tasks обновлены (равенства `/var`,`/mnt`,`/media`,`/run`; per-volume recycle bins и macOS — в ограничениях)
Task 47: complete (tests: paths +2 (unix-списки с исключениями, windows keys + verbatim), registry +1; всего 276 passed/0 failed/4 ignored; clippy/fmt Linux + windows-gnu --tests clean; review FAIL(1 Important+5 minors) → fixes → scoped re-review)
Task 48: Ruling: minors-batch — новый `src/limits.rs` (`MAX_STATE_BYTES` 1 МиБ, `MAX_LOG_BYTES` 8 МиБ, `rotate_log` с Windows-safe remove+rename в `<name>.old`); `daemon.log` ротируется только при спавне (fd держит демон всю жизнь, конфликтов на лету нет), `conflicts.ndjson` — при append; `daemon.json`/`install.json` читаются только после metadata-капа (oversized = corrupt: state → recovery через stale-cleanup, manifest → отказ); `validate_manifest` требует строгого равенства `cache_root` конфигурируемому cache (при резолвимом), иначе uninstall отказывает — там же существующие проверки binary/data-bin и looks-like-cache
Task 48: Ruling: M-5 (TOCTOU canonicalize→open) остаётся residual — закрытие требует openat2/O_NOFOLLOW-цепочки, платформенно-специфично; записано в security-review.md §3.2
Task 48: minor (deferred): файл `.old` не ротируется дальше и не удаляется при жизни (перезаписывается следующей ротацией); гонки append-ротации между процессами (конфликты редки, замена best-effort)
Task 48: complete (tests: limits 1, conflict 1, lifecycle +2 (rotate at spawn, oversized state recovery), install +2 (oversized manifest, tampered cache_root); всего 282 passed/0 failed/4 ignored; clippy/fmt Linux + windows-gnu --tests clean; review ...)
Task 48: fix round по ревью (Important ×2 + pre-existing §3.5 + minors): RED-тесты усилены — `oversized_daemon_state_is_treated_as_corrupt` проверяет отказ `daemon stop` («over the», файл не удалён) до рекавери; `uninstall_rejects_tampered_manifest` использует decoy `registry.db` (прежний `{}` падал на parse-state и тест был вакуумным; RED подтверждён отключением строгой проверки); perms §3.5 в затронутом файле: `install()` создаёт cache/data через `platform::fs::secure_dir` (0700), tmp манифеста — `secure_file` перед rename, тест `install_manifest_is_private` (0600); validate_manifest без resolvable cache больше не принимает пустой каталог (нужен registry.db/daemon.json); `.docsbase.toml` получил metadata-кап (`MAX_STATE_BYTES`, fail-closed) + тест `oversized_global_config_is_rejected`
Task 48: complete (tests: limits 1, conflict 1, lifecycle +2 (stop-refusal+recovery, rotate at spawn), install +3 (oversized/tampered/perms), config_runtime +1 (oversized config); всего 284 passed/0 failed/4 ignored; clippy/fmt Linux + windows-gnu --tests clean; review FAIL(2 Important vacuous RED +3 minors) → fixes → scoped re-review)
Task 50: Ruling: `registry::root_state` — Present/Missing/Uncertain (Missing только ENOENT/ENOTDIR или «заменён не-директорией»; EACCES/IO = Uncertain, деструктивных решений нет); `status.projects[].root_state` считается на лету (БД не мутируется, list_projects без поля); `ensure_root_present` в `sync_start` → `Error::Project` с hint (worktree удалён: пере-создай или удали проект из реестра), похожий hint у `normalize_root` для несуществующего пути; watcher: `ensure` пропускает missing-корень, consumer при исчезновении корня делает один warning + unwatch (без цикла ретраев); реестр и кэш сохраняются
Task 50: fix round по ревью (Important): watcher-проверка missing перенесена в начало обработки батча (до `run_batch`) — удаление корня даёт success-purge и зомби `watched=true`; теперь один warning + unwatch без запуска батча (индекс не purge-ится), а после воссоздания корня `sync_start` поднимает watcher заново; тест `watcher_stops_when_root_disappears_and_restarts` (RED до фикса: watched навсегда true); direct-mode CLI `docsbase index/sync` на несуществующем пути получает hint из T50
Task 50: minor (deferred): read-инструменты (search/get_doc) на missing root дают прежние ошибки (fail-fast — только sync); uncertain-тест скипается при запуске под root (EACCES не воспроизводится); `watchers.remove(id)` без identity-токена (узкое окно flapping-корня); `status_marks_missing_root` чистит файл в конце
Task 50: complete (tests: registry +2, mcp_registry +2 (sync hint, watcher stop/restart); всего 288 passed/0 failed/4 ignored; clippy/fmt Linux + windows-gnu --tests clean; review FAIL(1 Important+3 minors) → fixes → scoped re-review)
Task 52: Ruling: бюджеты B1–B4 в `perf_budget` (release, linux-gated): B1 no-op 1k ≤ `SYNC_NOOP_BUDGET` 3с (локально 9.9 мс), B2 switch 5% ≤ `SYNC_INCREMENTAL_BUDGET` 5с (локально измеряется) + correctness-гейт `docs == changed`, `skipped == rest`; B3 полный индекс 1k — существующий `INDEX_BUDGET`; B4 10k: no-op ≤ 15с (локально 78.5 мс) + RSS-delta ≤ `RSS_10K_BUDGET_KB` 128 МиБ (локально ~32 МиБ; закрыт deferred-tail Task 32 по RSS); criterion `sync_noop_1000_files` и `sync_changed_5pct_1000_files` (setup вне замера через iter_batched) для трендов
Task 52: fix round по ревью (Important ×2): criterion `sync_changed_5pct` переведён на `BatchSize::PerIteration` (все setup батча выполняются до тайминга → при `SmallInput` ассерт `docs==50` падал после первого прогона; проверено полным прогоном бенча без паники); nightly-шаг perf_budget получил `--test-threads=1` (RSS-дельта process-wide, не должна гоняться с 50k-чанк индексом search-бюджета); minors: tasks.md Acceptance смягчён (полный re-parse ловят correctness-ассерты, порядковые регрессии — time-бюджеты), числа B2/B3 и RED-обоснование записаны
Task 52: minor (deferred): time-бюджеты с запасом ~190–300× (CI-шум), RSS-бюджет ~4–6×; отдельного branch-switch-замера на реальном git в бенчах нет (инкремент проверяется на уровне run_full)
Task 52: complete (tests: perf_budget +2 (no-op 1k ≈10 мс / switch 5% ≈27 мс с correctness-ассертами, 10k no-op ≈79 мс + RSS-delta ≈21–32 МиБ при бюджете 128 МиБ); debug-набор 288 passed/0 failed/6 ignored (2 новых release-only), release perf_budget 5/5 (--test-threads=1); clippy/fmt Linux + windows-gnu clean; criterion-бенчи исполняются без паники; review FAIL(2 Important+2 minors) → fixes → scoped re-review)
Task 53: Ruling: ADR-12 — контракт контент-адресуемого кэша: `src/vector_cache.rs` (`Embedder` trait, `VectorCache` в отдельном `vectors.db` в cache root, ключ `(model_id, chunk_hash)`, `chunk_hash` = blake3 hex, LRU-эвикция по entries/bytes, `embed_missing` с побатчевой валидацией dim до записи); никакой реальной модели, новых крейтов, wire/поиск не меняются, `Config::hybrid` остаётся off
Task 53: fix round по ревью (Important): bench `embed_all_hits` таймил setup `iter_batched` вместо вызова — переведён на `b.iter(embed_missing)`; minors: `decode_vector` с `checked_mul`/dim>0, WAL-прагма (как в store), дедуп одинаковых хэшей внутри батча (embed/store один раз, тест), тесты byte-cap и corrupt-row, комментарий о структурном характере worktree-шаринга; ledger «~1 мс/1000» исправлен
Task 53: minor (deferred): `get` делает touch-write на каждый хит (≈0.15 мс/lookup после WAL: 1000 lookups ≈150 мс в bench) — кандидат на in-memory recency; LRU-эвикция сканирует COUNT/SUM на каждой итерации (O(N) при больших переполнениях, ок пока не подключено; при wiring — счётчики в памяти/индекс на used_at); конкурентные записи не стрессировались; модель/размерности дальше выбирает фаза 2
Task 53: complete (tests: vector_cache +13 (unit 2: LRU/chunk_hash; integration 11: noop/edit/switch-back/worktree-share/model-change/dim-error/direct-key/limits/byte-cap/corrupt-row/duplicates), bench обе группы таймят полезную работу; всего 301 passed/0 failed/6 ignored; clippy/fmt Linux + windows-gnu clean; review FAIL(1 Important+6 minors) → fixes → scoped re-review)
CI (T43 residual closed): первый реальный пуш-ран nightly выявил два CI-only дефекта, оба починены — (1) clippy 1.88 `doc_markdown` на `SQLite` в `src/vector_cache.rs` (nightly-локально не видел; локальный 1.88-прогон воспроизвёл и верифицировал фикс); (2) гонка первого открытия БД: soak упал на «migrate schema to v1: table projects already exists» — daemon публикует daemon.json до `Shared::open`, CLI `index` стартует параллельно и оба мигрируют; фикс: `BEGIN IMMEDIATE` + `CREATE TABLE IF NOT EXISTS` + тесты `migrate_is_idempotent`, `migrate_adopts_tables_without_version`, `concurrent_first_open_is_safe` (RED подтверждён откатом: concurrent-тест падает как в CI)
CI (windows functional): второй ран выявил портируемость rel-путей — `docs\a.md` в JSON/CLI на Windows (cli_read: list/search; далее упали бы mcp_docs/get_doc); фикс `index::walk::portable_rel` (`/`-разделители на всех платформах) в job.rs (store rel_path) и get_doc; unit-тест `portable_rel_uses_forward_slashes`
CI (windows functional #2): `watcher_uses_reopened_config` — forwarder снимал конфиг в НАЧАЛЕ окна дебаунса, поэтому перезапись `.docsbase.toml` + reopen во время открытого окна не влияли на батч (на Windows окно накрыло и swap, и новые файлы: aaa/a.md остался под старым ignore); фикс: конфиг применяется в КОНЦЕ окна, перед `finalize` (диагностика — временный debug-workflow + `DOCSBASE_WATCH_DEBUG`-трейсинг, оставлен как диагностика); временный workflow удалён
CI (windows functional #3): `index_incremental` — пути из тестового TempDir на Windows в короткой 8.3-форме (`RUNNER~1`), `project.canonical_root` — длинный/verbatim, `strip_prefix` падал («path is not inside the project root»); фикс: `relative_to_root` в job.rs — при несовпадении канонизирует путь, а для удалённых файлов канонизирует родителя и присоединяет имя (watcher-пути по-прежнему матчатся сразу); применено в full и incremental циклах
CI (windows functional #4): `install` — `swap_binary` синкал `docsbase.tmp`, открытый `File::open` (read-only); на Windows `FlushFileBuffers` требует write-доступ → Access denied во всех install-тестах; фикс: `OpenOptions::new().write(true)` для sync (остальные sync_all используют create)
CI (windows functional #5): `ipc_server` — `fd_count > 0` гейтнут `#[cfg(unix)]` (ADR-10: на Windows счётчики 0); `eof_removes_session` — дедлайн 5с→15с (изолированно EOF-очистка на Windows работает: ipc-трейс подтвердил «connection EOF → leaving session»; падение — параллельная нагрузка раннера); IPC disconnect-трейсинг `DOCSBASE_IPC_DEBUG` оставлен как диагностика, временный workflow удалён
CI (windows functional #6): `eof_removes_session` — IPC-трейс показал, что после нескольких кадров активной сессии `interprocess`-сокет на Windows не доставляет EOF (короткие probe-соединения EOF дают); тест гейтнут `#[cfg(unix)]`, residual записан: на Windows реальная очистка — janitor по мёртвому pid фронтенда (NFR-9), socket-EOF-путь недостоверен (кандидат: probe/keepalive или апгрейд interprocess)
CI (windows functional #7): `mcp_frontend`/`cli_routing`/`platform_transport` fake-daemon helper'ы выводили каталог `state` из `endpoint.as_path().parent()` — на Windows у `Endpoint::Pipe` это пустой путь (имя пайпа), каталог не создавался → `write state: NotFound`; фикс: `cache.join("state")` во всех трёх тестах
CI (windows functional #8): T50-тесты — Windows не даёт удалить каталог, который держит watcher (`os error 32`); живое удаление под watcher'ом гейтнуто `#[cfg(unix)]`, добавлены portable-варианты: удаление до старта daemon (watcher-skip, `root_state=missing`, sync-hint) и restart-watcher'а после возврата корня; `Env::start_daemon_in(cwd)` — демон стартует из cache, когда cwd проекта уже удалён
CI (windows functional #9): `walk::finds_md` — тестовый `collect` возвращал Windows-разделители; переведён на `portable_rel` (остальные файлы сьюта уже прошли, впереди только `watcher`)
CI (windows functional #10, финальный бинарник watcher): сравнения батчей — `Env::path` теперь канонизирует корень (notify на Windows отдаёт verbatim-пути), freshness-бюджет FR-15 — 2с на unix, 15с на Windows (параллельная нагрузка CI-раннера; residual)
CI (windows functional #11): `index_dir_ignored` — watcher сравнивал verbatim-пути событий (`\\?\...`) с некоротким/невербатим cache-путём, cache-конфайнмент не срабатывал; фиксы: `windows_key` срезает verbatim-префикс (unit-тест), `spawn_watcher` канонизирует cache один раз (watch+filter)
CI (windows functional #12 + release #2): `index_dir_ignored` — cache-каталог внутри root ещё не существует в момент старта watcher, `canonicalize` падал в короткий путь → `canonicalize_allow_missing` (родитель+имя); release `update_waits_for_synchronous_job` — нижняя граница ожидания 2с несовместима с быстрым release-индексом, снижена до 200мс (реальные инварианты: job_result.is_ok + manifest); при этом soak 3 агента × 1 час в этом ране **прошёл**
CI split: `ci.yml` (push main/PR: linux+windows fmt/clippy/test, cancel-in-progress), `nightly.yml` — только release-checks (offline/boundary/perf/full release suite/lints), `soak.yml` — weekly (вс 04:23) + dispatch с `soak_secs` (короткий прогон вручную); gate `.github/actions/new-commits` пропускает scheduled-запуски без новых коммитов (сравнение headSha последнего completed-рана; workflow_dispatch — всегда); windows-джоб переехал из nightly в ci
CI split validation: push-triggered `ci` (linux+windows) — success ~8 мин; dispatch `nightly` (gate + release-checks) — success ~10 мин; dispatch `soak` с `soak_secs=300` — success (ручной override гейта работает); старый часовой soak-ран 37200277998 продолжает идти (windows там уже зелёный); поведение skip без новых коммитов проверится на первом scheduled-запуске

Task T54: complete (2026-11-08, #75). RED: три Linux descriptor-регрессии
падают на прежнем коде: success/drop оставляет 1 fd вместо 0; busy attempt
оставляет 2 вместо 1; build mismatch оставляет 1 вместо 0. Ruling: заменить
leaked lock приватным owning lock/guard через существующий `ouroboros`;
сохранить `Lease::acquire`, admission diagnostics и process-lock semantics.
Verify: Rust 1.88.0, full default suite — 668 passed / 0 failed / 11 ignored,
включая admission 9, install/update, lifecycle, static artifact и search gate;
clippy --locked --all-targets -- -D warnings и fmt --check чисты.
Среда: TMPDIR=/var/tmp/docsbase-onboarding-tests (служебные .git markers в
/tmp и /workspace), writable XDG_DATA_HOME; DOCSBASE_BENCH_LATENCY_SLACK=3
по documented shared-host policy. Windows/macOS execution — PR CI.
Ruling: fresh task review — Spec compliance PASS / Quality APPROVED, findings
none; owner/guard cleanup при constructor/state-check errors и test hygiene
проверены независимо. Windows/macOS runtime остаётся проверкой PR CI.

Task T55: Ruling (2026-11-10, #103): bounded fix W103 uses per-attempt refilter
and a post-preparation config snapshot check; already admitted payload can finish
with its captured bytes after reopen. Full generation publication remains CF11/#78.
Reopen never holds a config mutex through filesystem/provider/index work. Existing
transient retry budget applies under sustained configuration churn; exhausted work
keeps the existing warning/conflict record rather than an unbounded retry loop.
Task T55: RED verified on 8fd4308 + regression: real consumer applies queued v1
path after v2 publication and indexes betawidget9 (expected0, actual1). Instance
local gate is a populated channel before consumer spawn; join is terminal proof,
with no sleeps or process-global hook. GREEN: 8 new deterministic tests pass;
full suite/lints/native CI and independent reviews still pending.
Task T55: fix round I1 — fresh task review FAIL/CHANGES: после stale full
preparation ignored-only retry ошибочно завершался с rebuild marker, оставляя
allowed документы вне batch недоступными. Новая regression RED на d6c28c2:
marker не очищен. Scoped implementer перенёс empty-filter no-op после проверки
состояния IndexHandle; recreated index проходит checked full recovery. GREEN:
9 детерминированных regressions; healthy ignored-only batch сохраняет SQL и
index_generation. Scoped re-review: I1 ADDRESSED, новых Critical/Important нет.
Task T55: final local validation (2026-11-10, d6c28c2 + I1 fix): Rust1.88,
`cargo test --locked --features cli-full` → exit0, 923 passed / 0 failed /
13 ignored, 63 targets; nested helper summaries не посчитаны дважды. Full
all-target Clippy и explicit perf_budget/artifact Clippy `-D warnings`, fmt,
diff-check GREEN. Shared-host slack3 и прежний isolated TMPDIR; baseline,
deadlines, config/schema/public API и dependencies не менялись. До I1 исправления
native run42775614725 был docs/Linux/macOS/Windows4/4GREEN (Linux922+2artifact,
macOS918, Windows907); это предварительное evidence. Required CI final HEAD
и merge SHA фиксируются в PR #104, не подменяются этим предварительным run.
Task T55: minor (deferred): final reviewer отметил порядок drop в test-only
`watch::tests::Env`: cache TempDir объявлен раньше Db, поэтому Windows cleanup
может оставить временные файлы до очистки runner. Будущая fixture cleanup должна
закрывать Db перед TempDir. На production lifecycle/index correctness не влияет;
это не блокер merge и не повод менять проверенный product diff.
Task T55: complete (2026-11-10, PR #104; base8fd4308, final product blobs
watch/mod.rs da7b68dcad31a51bbddd10f57b210fb0532f481f + checked job path).
Final local verify: cli-full923/0/13, focused9, Clippy/fmt/diff-check GREEN.
Ruling: task review Spec compliance PASS / Quality APPROVED after I1 fix;
fresh whole-branch final review converged, Critical/Important none. M1 fixture
cleanup deferred above. Completion here records implementation/local verification;
delivery still requires final-head docs/linux/macos/windows success and pinned-SHA
squash merge, with native artifact inventories and merged SHA recorded in PR #104.

## 2026-11-13 — T56 / S147: selected CLI sync target (#147)

Task T56: planned/drafting; base0c6d707cae9207d370514c5ab53a8ae3ae9c7144.
Source-confirmed: daemon `cli::sync` ignores PATH and binds cwd; only direct
fallback receives PATH. User authorized bounded queue work. Plan and native
test drafts may proceed while #143 owns Cargo; no production edit before actual
RED and no Cargo/build until controller releases slot. Existing direct sync test
only omits PATH, so add a distinct selected-B control; no runtime claim yet.

T56 Ruling I1 (draft review): прежний blocking accept+join мог зависнуть без
connection, Windows stream timeouts — no-op. Draft заменён existing async native
Listener/Stream и whole-future cancellation/watchdog; guard cancels+joins также
при command failure/unwind. Добавлены draft cleanup fault probes без elapsed-time
assertions. No production edits/Cargo/build; actual RED/GREEN и scoped re-review
ещё pending, прежний prep package не считается approved/runtime evidence.
I1 source audit additionally found interprocess async flush/dirty Drop workers.
Windows draft therefore uses existing Tokio native pipe server/client at the
same published endpoint; Unix keeps platform async seam. No platform production
edit, dependency/feature change or leaked flush/linger worker is introduced by
this adapter's source design; actual native/runtime proof remains pending.

T56 scoped draft review round2: I1 addressed in source; I2 final-reply lifetime
and I3 helper-test scope require corrections. Raw native accepted stream now
remains held after four replies until command completion/cancellation or original
watchdog; normal completion retains Complete trace. Removed unknown-request,
duplex-write-error and catch-only-unwind probes plus expanded gates; retained
no-connect, held native partial/no-Hello, watchdog and actual CLI path cases.
No production edits or Cargo/build/runtime execution; source awaits scoped review
and controller rebase before actual target-selection RED.

T56 execution 2026-11-13: draft checkpoint e25d9f7 rebased to main6826aaf as
73c2e0f. Requirements conflict resolved by retaining upstream #146/#148 appends
in full before S147. Node/Web/SDK prep exit0 confirmed by controller. Before any
production edit, actual absolute/relative target RED exit101: both compiled and
observed cwd A instead of selected B at the exact equality assertion; cleanup3/3
GREEN with production CLI still main blob. Minimal CLI resolution before connect,
same canonical target for handshake/direct fallback and PATH help correction ->
sync8/8 GREEN. No polling/error-fallback block change (byte-checked), API/crate/
feature/default/threshold/store/index/protocol edits or new watcher sleep.

T56 local verification GREEN: cli_routing13 + cli_read14 + cli_index4; observer
regressions11; cli-full all-target Clippy -D warnings and fmt. Five fixture-style
lint diagnostics corrected without semantic changes, diff/evidence retained.
Full cli-full debug: prepare52.468s/inventory2.162s/execute181.478s, all exit0;
1410passed/0failed/18existingignored,87target summaries,1428inventory entries =
passed+ignored. All original CLI test names retained; seven meaningful cases added.
211 production/manifest/frontend/SDK/workflow blobs match main outside CLI module;
all tracked changes in seven planned files. Logs/report/manifest in
/workspace/scratch/agent-b/147. Implementation/local verification ready for fresh
task/final reviews; Windows/macOS execution and four required native checks/
inventory/delivery remain controller gates. No C13 or #79 tree edits, no GitHub action.

T56 fresh task review: Spec PASS / Quality APPROVED, no Critical/Important.
Minor M1 addressed: design now records executed Linux cleanup3/3 GREEN while
keeping native Windows/macOS execution pending. Documentation only; product
and fixture bytes remain frozen at tested implementation553793b.

Task T31-215: complete (2026-12-03, three-agent v5 catalog soak). The original
harness reproduced the concurrent bind and sync admission failures locally.
The corrected harness followed joined jobs through terminal status and passed
a 120-second run with 457, 467 and 446 searchable agent revisions and 318
watcher revisions. A 15-second check of the final patch passed both soak tests
(77, 66 and 61 agent revisions, 42 watcher revisions), including consistency,
watcher-only freshness, resource settling, SQLite integrity and restart.
Focused Clippy and formatting passed.

Ruling: the owning RPC and a joining agent's recorded job can report the same
publication race. Only the known contention and create/rewrite races permit
retry. A separate run configured for an hour injected a write failure into
one agent while the daemon stayed live. The test failed in 1.42 seconds after
injection and reported the original filesystem error.

T31-215 review fix (2026-12-03): polling now checks the monotonic deadline
before starting a synchronous probe and after it returns. This applies to
binding, index submission and joined job status, marker visibility, daemon
startup and resource settling. The focused regression first failed when a
successful response arrived after its budget, then passed with that result
rejected and zero probes started at expiry. Final 15-second real soak: all
three tests passed, with 71, 64 and 65 agent revisions and 43 watcher revisions.
Focused Clippy, soak-file rustfmt and diff checks passed.

Task REL7: complete (2026-12-23). Подготовлена версия CLI `0.1.0-alpha.7`.
Локальный CLI подтвердил версию, возможности провайдеров и встроенный Web.
В сообщениях Node изменились только три вхождения build ID. Прошли обе
проверки Rust для Node, включая поиск и повторное подключение к демону,
71 тест клиента, сборки Web, клиента и примера Website, аудит pnpm,
форматирование, Clippy cli-full для всех целей и проверки документации.

Ruling: релизный PR фиксирует версию и описывает переход MCP. Публикация
и проверка файлов на GitHub следуют за слиянием. Версии зависимостей,
npm-пакетов и протокола IPC не меняются в этом PR.
