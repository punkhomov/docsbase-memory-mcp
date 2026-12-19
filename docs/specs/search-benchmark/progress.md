# Search Benchmark — Progress Ledger

Ledger исполнения `docs/specs/search-benchmark/tasks.md`. Одна задача — одна
запись при коммите. Ruling фиксируют принятые решения; minor — что отложено.

- Task T1: complete (2026-10-19). Fixture schema + validator + harness
  skeleton: `tests/support/{mod,bench}.rs`, `tests/search_bench.rs`.
  Verify: `cargo test --locked --test search_bench` → 18 passed;
  `cargo fmt --check` clean;
  `cargo clippy --locked --all-targets -- -D warnings` clean.
  Ruling: wire-форма `lines` — явный `Deserialize` из `[start, end]`
  (FR-2), без опоры на неявное поведение serde; `validate_queries` именован
  и сигнатурен по брифу (manifest грузится из `corpus/MANIFEST.json`
  внутри); `lexical_jaccard` — множества токенов `IdentifierTokenizer`;
  corpus/query size bounds — в T6 (`fixtures_are_valid`, чанки требуют
  T2-env); `queries_hash` — в T10 (baseline); absent lines валидируются
  наравне с expected (FR-10). Review: fresh-reviewer FAIL → fix round
  (12 findings) → re-review: 10 addressed, 2 закрыты кодом
  (manifest escape-gate, rerank pin string coverage); minor (deferred): нет.
- Task T2: complete (2026-10-19). Legacy corpus + parity: побайтовая копия
  10 `.md` (без `baseline.json`, `diff -r` чистый кроме него), `legacy.json`
  (12 кейсов, k=3, `source="legacy"`, absent trap с `reason` + 2 reviewers),
  `legacy-baseline.json` (копия старого baseline), `BenchEnv`/`build_env`
  (copy tree, `ensure_project`, `run_full(Config::default())`, 10..=10,
  chunk join invariant), `run_legacy_parity` (Bm25, hit/absent_hit vs
  legacy-baseline, nDCG diagnostic). Verify:
  `cargo test --locked --test search_bench legacy_parity_matches_old_baseline`
  → 12/12 parity, полный сьют 19 passed; fmt/clippy clean. Ruling: reviewer
  FAIL про `reviewed_by` у всех 12 legacy-кейсов отклонён — T2 Step 3
  перечисляет поле, но ≥2 требует только FR-26 (critical/absent);
  legacy-классы некритичны, absent только у legacy-10 (2 reviewers есть).
  Minor закрыты кодом: per-case dump при mismatch, join по (query, class),
  verbatim reason из брифа.
- Task T3: complete (2026-10-19). Content A: 22 документа
  (`ru/`, `en/`, `api/` + 2 frozen-real: `docs/MCP.md`, `docs/QUICKSTART.md`,
  license MIT, `blake3`/`frozen_at` в `MANIFEST.json`), 32 кейса
  (ru 12 / en 10 / id 10, все с `lines`+grade+notes, ловушки с `reason` +
  2 reviewers). Verify: `query_group_a_is_valid` (счётчики + полная
  валидация) зелёный, полный сьют 20 passed / 1 ignored; fmt/clippy clean.
  Ruling: adjudication 8 ловушек отдельным агентом до коммита — 8/8
  CONFIRM (релевантность absent, лексическая правдоподобность, точность
  reason и строк). Reviewer: PASS/APPROVED + 4 minor (слабые
  флективные дистанции ru-morph-05, en-morph-09/10, частичный спан
  ru-morph-09) — исправлены в таске. T6 наследует чистую группу A.
- Task T4: complete (2026-10-19). Content B: 16 документов
  (`phrases/` 6: exact/bag-of-words пары + 3 pure-trap; `cjk/` 5: зеркальные
  пары 新年/新聞, 地下鉄/地下室 + 北京; `ar/` 5: same-root пары
  مكتبة/مكتب, مدرسة/درس + بوابة), 30 кейсов (phrase/cjk/arabic по 10,
  quoted phrase queries, vocalized مَكتَبة — харакат сносит нормализация).
  Verify: `query_group_b_is_valid` (счётчики + полная валидация 6 срезов),
  сьют 21 passed / 1 ignored; fmt/clippy clean. Ruling: adjudication
  11 ловушек отдельным агентом до коммита — 11/11 CONFIRM. Reviewer:
  PASS/APPROVED + 1 Important (ar-06 спан без второго терма → [5,5])
  + 3 minor (cjk-02 произвольный спан → точный compound-запрос;
  group A тест возвращён к slice-standalone валидации; 7/10 unquoted —
  оставлено: 3 quoted + 3 quoted-trap уже тестируют порядок, варианты —
  робастность). T6 наследует чистые группы A+B.
- Task T5: complete (2026-10-19). Content C: 24 документа
  (`mixed/` 4: RU/EN/CJK миксы; `semantic/` 7: парафразы; `traps/` 13:
  зеркальные near-duplicate ловушки), 38 кейсов (mixed 10 / semantic 14 /
  hard 14). Verify: `query_group_c_is_valid` (счётчики + полная валидация
  9 срезов, Jaccard-гейт), сьют 22 passed / 1 ignored; fmt/clippy clean.
  Ruling: adjudication 27 кейсов (13 trap + 14 semantic): 9 REJECT —
  4 парафраза оказались BM25-тривиальны (переписаны в настоящие
  парафразы: sem-03/05/09/11), 5 причин неточны (перепроверены грепом
  по текстам ловушек, включая невыявленные тем же классом ошибки
  в hard-07/12). Второй круг ревью: reasons сверены дословно с текстами
  (подстрока ≠ токен: `config` в `configurable` не считается; `trace`
  отсутствует в debug-доке).   Minor: notes sem-03/05 уточнены.
- Task T8: complete (2026-10-19). Метрики и агрегаты: checked-in
  `NDCG_DISCOUNT[20]` (литералы спеки дословно, Decimal-аудит: в пределах
  1 ulp от истинных; `LOG10_2` бит-в-бит), `evaluate_case`/`evaluate_at`,
  `EarlyMetrics` (= spec: только @3), `OutcomeMatrix` by-slice,
  `aggregate_slices`, `bootstrap_ci` (nearest-rank 24/974, канонический
  xorshift64*), `delta_report`, `classify_case`. Verify: 10 unit-тестов
  с ручными примерами + aggregate/delta тесты, сьют 40 passed;
  fmt/clippy clean; `cargo tree` без reqwest. Ruling: единый предикат
  `matches_hit` (path + lines-if-given) для gain/recall/MRR/overlap/
  forbidden — подтверждён focused-ревью как буква спеки (§5.6 generic
  sentence + `grade` clause + ADR-B2); path-only gain отвергнут.
  Review: PASS/APPROVED → fix round (9 minor: таблица→20 по спеке,
  canonical PRNG, имена/структуры по спеке, nearest-rank, untested
  forbidden-ветка покрыта, лишние allows убраны) → re-review: всё
  addressed, новой поломки нет. Minor: T6 RED-игнор остаётся до DELTA-2.
- Task T7: complete (2026-10-19). Replay fixtures + config runner:
  `VectorFixture` (manifest + `.bin` raw LE f32, atomic write, offset/len/
  finite/dim checks), `RerankFixture` (exact-set pools, top_n/index/usage
  validation, atomic write), `ReplayEmbedder`/`ReplayReranker` (fail-closed),
  `stages_for` (4 configs), `run_config` (warm-up, per-case limit,
  citations parse), `preload_vectors`. Verify: 5 новых тестов
  (missing hash, exact-set incl. order/top_n splits, out-of-range index,
  fetch window 50 на 60-doc probe, 4-config citations с record-then-replay
  reversed rerank — доказывает что стадия применяется), сьют 27 passed
  / 1 ignored (+T6 RED как planned); fmt/clippy clean; `cargo tree`
  default без `reqwest`. Ruling: record-then-replay в тесте — скаффолд
  для T9 `CollectingReranker`, не циркулярность (пулы строятся из
  наблюдаемых candidate set'ов, перевёрнутый порядок доказывает применение
  rerank); dense-вектора — детерминированные фейки (только для тестов).
  Reviewer: PASS/APPROVED + 9 minor, все закрыты кодом в таске (empty-guard,
  ссылка §5.1→§5.5, alignment-чек, load-time top_n/dup-пулы, chunk_id
  fail-closed, split set-vs-top_n атрибуции, Arc-фикстуры по дизайну,
  ConfigId Ord, T6-тест вне скоупа T7).
- Task T9: complete (2026-10-19). Record mode: `record_fixtures_with`
  (embed chunk_texts + queries → `write_vector_fixture` + `preload_vectors`,
  rerun Bm25Rerank/RrfRerank под `CollectingReranker` → exact-set pools →
  atomic `write_rerank_fixture`), `CollectingReranker` (records post-truncation
  presented docs + query-keyed top_n), `atomic_replace` (fsync+rename, no
  temp files left), `FmtUsage` Display, `VectorFixture::get`. Verify: 3 новых
  теста (record→replay byte-identical citations на reversed rerank —
  доказывает что replay идёт с диска а не из in-memory; atomicity на
  embed-fail и rerank-fail — файлы untouched; pin-mismatch rejected by
  `parse_model_pin`), сьют 43 passed / 2 ignored (T6 RED до DELTA-2 +
  corpus-inventory print); fmt/clippy clean incl. `--features hybrid-remote`;
  `tests/search_bench_live.rs` (ignored smoke: live record 5 docs/2 cases +
  offline replay 4 configs, только с экспортированным ключом).
  Ruling: self-review (stop-инструкция, fresh-reviewer отложен); два
  по-ходу фикса — `corpus_hash` контракт унифицирован на сам корпус
  (было двойное `corpus/corpus`), `record_*` берёт `&Arc<dyn Embedder>`.
- Task T6: complete (2026-10-19). DELTA-2 принята решением заказчика:
  FR-1 500–1000 → 200–400 чанков (замер 62 дока → 132 чанка при
  MAX_CHUNK_CHARS=1500; масштаб отдаём внешним бенчам как primary,
  внутренний корпус — на глубину). Контент: +16 доков (78 всего),
  +22 кейса (122 всего): `multi/` 8 доков в 4 топик-кластера × 12 кейсов
  mr-01…mr-12 (по 2–3 expected, grade-1 с notes про разрыв), `boundary/`
  8 доков × 10 кейсов lb-01…lb-10. Размещение ответов измерено чанкером:
  8/8 primary-спанов boundary straddle разрез или лежат в оверлапе
  (видны из двух чанков), lb-09/lb-10 — глубокие ответы (честно указано
  в notes). Pooling (FR-29, BM25 top-5): все 22 grade-2 primary в top-5
  (в основном rank 1–2); confusables (traps/config-json, log-trace,
  frame-budget) всплывают рядом с expected — задокументированы, не
  благословлены. MANIFEST: +16 записей с blake3. Verify: `fixtures_are_valid`
  GREEN (78 docs, 122 cases, 300 chunks, sliced minimums, DELTA-1 gates);
  сьют 44 passed / 1 ignored; fmt/clippy clean.
  Ruling: fresh-reviewer adjudication (22/22 CONFIRM с правками): B1 —
  второй reviewer на все кейсы; B2 — mr-05 += heartbeat g2, mr-10 +=
  retention g2 (оба primary не покрывали вторую половину запроса);
  ACCEPT A1/A2/A6/A7/A8/A9/A10(g2)/A11 + notes-предложения; REJECT
  A3/A4/A5/A12 как absent — gate-break (ловушки в топе над expected
  покраснили бы baseline с первого дня; FR-10 + FR-14(a)). Отклонённые
  ловушки (frame-budget vs 64MB/контракт, backup-journal vs миграция,
  index-rebuild vs проверка бэкапа) записаны как кандидаты в будущие
  hard_negative, когда ранжирование разведёт их с expected. Reviewer minors:
  слабейшие grade-1 (mr-02 http-сторона, mr-08 levels-сторона) и
  single-expected mr-07 — на пересмотр в T7+ pooling, сейчас честные notes
  спасают. A1-спан уточнён [84,87]→[85,87] (84-я строка пустая).
- Task T10: complete (2026-10-20). Baseline/gate/report: `Baseline`,
  `Report` (+`deltas` via paired nDCG, `warnings`), `Failure`/`FailureKind`
  (12 kinds), `gate_failures` (FR-14 a–ж: versions/hashes/pins, forbidden,
  hit/nDCG drops, slice regressions, missing/extra config, case/slice drift,
  legacy parity), `latency_failures` (pure math, Linux-gating at call site),
  `discrimination_failures` (FR-28 six rules), `quality_json` (deterministic,
  no latency/timestamps), `write_baseline` (canonical skip-if-identical +
  atomic), `replay_stages` (fail-closed pins), `regenerate_from_fixtures`,
  `run_config_timed` (per-call latency; `run_config` delegates).
  Verify: 15 новых тестов (7 FR-14 failure kinds по отдельности, improvement
  pass, 2 sabotage end-to-end, determinism, latency math, baseline IO incl.
  SC-9 restamp, discrimination 6+1, missing-file hard fails); сьют 59 passed
  / 3 ignored; fmt/clippy clean; полный default-сбор зелёный.
  Ruling: fresh review NEEDS CHANGES → все 8 принято и закрыто кодом:
  (1) skip-compare по canonical без generated_at/index_build_ms (SC-9);
  (2) legacy nDCG через NDCG_DISCOUNT вместо libm log2 (к Baseline bytes
  кроссплатформенны; parity не затронут — сравнивает только hit/absent);
  (3) quality_json покрывает legacy_corpus_hash + legacy_parity;
  (4) replay_stages bail на дублирующем пине (FR-25 fail-closed);
  (5) paired_ndcg-None → warnings, missing/extra slice → CaseDrift
  (переименование класса больше не молчит); (6)(7) добавлены тесты
  LegacyMismatch, exact-0.02, generated_at, bench_version, хэши/пины,
  extra-config, zero-entry coverage; (8) compute сидит все классы в 0
  (документировано: полнота из compute, не из сигнатуры). Отклонений нет.
  Sabotage-механика зафиксирована: rerank-тест пинит b.md (length-norm бьёт
  5×TF — измерено), shuffle-тест на BM25-tied тройке с self-calibration
  top-2 (2-доковый вариант давал точную RRF-ничью 1/61+1/62 — тоже измерено).
  minor: `Baseline.index_build_ms` (требует FR-22, в дизайне §5.8 поля не
  было — расхождение зафиксировано здесь, гейт поле игнорирует).
- Task T11: complete (2026-10-21). Record mode enforces determinism:
  warm-up presentations polluted pools AND the provider is not
  bit-deterministic across calls (same query embedded twice → different
  RRF order), so observation now runs through the just-recorded fixture
  (`observe_rerank_pools` + `observe_pools_is_deterministic` test).
  Recorded under production pins: 520 vectors (300 chunks + 193 queries …
  exact counts in manifest), 364 rerank pools (warm-up dedups by key).
  NFR-2 guard: `write_vector_fixture` sweeps orphan `.bin`s after the
  manifest commit (re-records used to pile orphans: 4 bins found and
  removed) + `vector_rewrite_sweeps_orphan_bins` test. Fixtures now
  5.5 MiB total (was 11.4 MiB with orphans).
- Task T12: complete (2026-10-21). +54 cases, +3 en docs (irregular
  morphology), bounds 60–85 docs / 120–200 cases (DELTA-2 amendment).
  Fresh review: 70 CONFIRM, 1 notes fix (enm-15 `written` occurs in 2
  non-relevant docs), 0 REJECT; singleton-query design ACCEPTED;
  mix-14..16 stay under boundary. Pooling (FR-29): every new primary
  verified top-5 + confusables documented (A3–A5/A12 rejected as absent —
  gate-break, recorded as future hard negatives).
- DELTA-3 (2026-10-21): FR-10 rank-1 trap rule + known-failures tolerance
  (gate fails only on NEW failures; fixed surface as improvements).
  Rank-1 traps: ar-01 (office ties library — genuine engine defect, tracked
  as issue #47), hard-07/08/10, hn-19/22 (6 cases, 9 known entries).
  Policy: verdict is a required check; merge on red needs human override
  in PR. Trap ranks below 1 → diagnostics, not failures.
- Free defaults (FR-33): `nemotron-3-embed-1b:free@d2048` +
  `nemotron-rerank-vl-1b:free`. Pilot: Rrf 18 vs 15 hits / 0.594 vs 0.512
  nDCG (20 queries); rerank top-1 6/6. Fixed dims (no MRL — HTTP 400
  otherwise, caught by probe). Record pacing for `:free` (20/min).
  Privacy note: free routes may train on prompts; paid stay available
  via explicit `models use`. Previous paid fixtures deleted (superseded).
- models-use CLI: `docsbase models use --embedding/--dims/--rerank/--window/--dry-run`
  (manual-only, no discovery); validates shapes, probes once per stage,
  merges into `.docsbase.toml` preserving other keys. Fresh review caught:
  resolve returned bare table (dry-run printed unpinnable fragment) —
  fixed + roundtrip regression test; spec/CI incoherence (advisory claim
  vs required job) — fixed by required-check-with-override policy.
- Verify: full suite 64 passed / 2 ignored; discrimination green on free
  fixtures (saturated 0.694, sem disagreements 10, rerank 6, all slices
  covered); fmt/clippy clean (default + hybrid-remote).
- Ruling: self-gate in regen can only yield ForbiddenHit (versions/hashes/
  pins/deltas identical by construction; latency/discrimination not in
  gate_failures) — verified: live baseline.json known_failures are 9/9
  ForbiddenHit. Fixed-known re-matching stale entries is prevented by
  the documented fix→regen requirement (DELTA-3/FR-15).
- Task T13: complete (code + units; live execution pending free-tier reset).
  `RecordingTransport` (usage parse + cost cap per request),
  `estimate_cost_usd` (free $0 / qwen $0.01+M / cohere $0.001/call, unknown
  fail-closed), `cost_cap_from_env` ($1 default), `check_cost_cap`,
  `pareto_frontier`, `live_measurement` (ignored, writes
  `target/search-bench/live-report.json` with quality/latency/usage/cost/
  pareto + baseline deltas), `PacingEmbedder`/`PacingReranker` for the
  free 20/min tier, index-time backfill in live runs (production parity).
  Verify: 5 unit tests (cap, usage parse both shapes, live report shape,
  pareto dominated/frontier); live_measurement ran 12 min then hit the
  free DAILY cap (1000/day, resets 00:00 UTC) — code path proven to the
  cap, full report pending reset. Free-tier lesson recorded: bulk jobs
  need pacing (done) + daily-cap chunking (record in slices if needed).
- Task T14: complete. `bench-live.yml` (weekly + dispatch, artifact upload,
  continue-on-error, advisory by design). Old harness retired
  (`tests/search_quality.rs` + `search-quality/baseline.json` deleted;
  corpus stays for `search_golden`; legacy parity was green 12/12).
  AGENTS.md: bench commands + DELTA-3 policy (required check, human
  override in PR; live advisory). Design §5.8 aligned (rank-1, known set).
- Ruling: fresh review NEEDS CHANGES → all accepted: Blocker 1 (models use
  wrote rootless fragment — wrapped in `hybrid` + roundtrip regression
  test); Blocker 2 (advisory-vs-required incoherence — required check +
  human override); M1 (dims without embedding rejected), M2 (window kept
  when unset), M3 (ends_with + skip-first pacing + dedup before scoring),
  M4 (known rank-1 traps in diagnostics), M5 (fix→regen documented),
  M6 (tolerance test from a real gate Failure; sticky test renamed),
  M7 (trimmed model ids). T13 live execution is the only open item
  (blocked on the free daily reset, not on code).
- Task T13: complete (code + units; live execution blocked on the free
  daily cap — 1000/day, resets 00:00 UTC; rerun after reset, report lands
  in target/search-bench/live-report.json). `RecordingTransport`
  (usage parse + per-call cost + worst-case preflight cap),
  `estimate_cost_usd` (free $0 / qwen $0.01+M / cohere $0.001/call,
  unknown fail-closed), `cost_cap_from_env` ($1 default, garbage counts
  as unset), `pareto_frontier`, `live_measurement` (ignored, paced,
  backfills dense cache like production, asserts cap). Free-tier pacing
  for both embed and rerank (`PacingEmbedder`/`PacingReranker`, 4 s).
  Verify: 5 unit tests (cap incl. exact-fit, usage shapes, cost table,
  report shape, pareto) green; live run started, hit the daily cap at
  backfill (no report yet — expected, not a code defect).
- Task T14: complete. `bench-live.yml` (weekly Monday 06:00 UTC +
  dispatch, continue-on-error, artifact upload; secret
  `OPENROUTER_API_KEY`). Old harness retired (test + old baseline.json
  deleted; corpus stays for search_golden; parity was green 12/12).
  AGENTS.md: bench commands + DELTA-3 gate policy (offline required with
  human override; live advisory). Design §5.8 aligned (rank-1,
  known-failures, fix→regen). Search-quality ledger closed with successor
  pointer. Full suite: default 516 passed, hybrid 546 passed, 0 failed.
- Reviewer (final): B1 double-count fixed via spent deltas; B2 paid-rerank
  substring fixed to require `:free`; B3 stale refs fixed
  (search_bench message, AGENTS map, tantivy comment, hybrid_live docs).
- Review fix round (2026-10-21, 7 findings, all accepted):
  R1 diagnostics persisted — `Report.trap_diagnostics` + `attach_trap_diagnostics`,
  in `quality_json`, `target/search-bench/gate-report.json` (offline gate),
  `trap_diagnostics` in `live-report.json` (`trap_diagnostics_persist_in_report`
  test); R2 `models use` writes atomically (temp + rename) and validates the
  merged table — stale window/zero dims/blank model/unknown ranking fail with
  fix hints (3 new unit tests); R3 docs unified — README links point at
  `legacy-baseline.json`, one bound set 60–85 docs / 120–200 cases (FR-1/FR-2,
  §8, layouts, tasks T6 + dated correction of the 120–180 amendment), ADR-B4
  1024→2048, report-shape example pins → free defaults, DELTA-3 carries the
  diagnostics implementation note; R4 cost cap realigned to the spec contract
  (`DOCSBASE_BENCH_COST_CAP_USD`, $2 default) in code + workflow, pinned by
  `cost_cap_default_is_two_dollars`; R5 `hybrid_live` smoke asserts against
  `EmbeddingCfg::default().dimensions`; R6 gate policy names the enforceable
  entity (required `linux` job, not the test name) in AGENTS/requirements/
  bench-live comment; R7 ar-01 tracked as issue #47 and linked in the ledger.
- Review fix round 2 (2026-10-21, 3 findings): R8 `bench-live.yml` gains
  top-level `permissions: contents: read` like the other workflows; R9
  `cost_cap_from_raw` rejects infinities (`is_finite` — a mandatory cap
  cannot be disabled by `inf`/`1e999`; NaN already fell through) + pin
  tests via the pure function; R10 `models use` gets CLI end-to-end coverage
  in `tests/smoke.rs` (dry-run prints a paste-ready `[hybrid]` table and
  writes nothing; bare invocation fails loudly) — units covered the merge,
  E2E covers the wiring.
- Blocker 1 resolved (2026-10-21, customer-approved): FR-10/FR-8/FR-14(a)/
  SC-5/P2 rewritten as the rank-1 rule (DELTA-3) — spec matches code and the
  `rank1_forbidden_only` test; design §5.6 rule updated; rollback rejected
  (corpus is built for top-10 traps, zero-tolerance could never go green).
- Blocker 2 noted minimally (2026-10-21, no inflation per customer):
  CONFIG.md carries the true free defaults + a short privacy note, README/
  README.ru one line, CHANGELOG entry, `models use` prints a one-line
  stderr note for `:free` routes (FR-33 condition now met in docs + CLI).
- Blocker 3 deferred (customer decision): FR-2 `reviewed_by` ≥1 for ordinary
  cases stays unenforced; risk-based validator (≥2 critical/absent) stands.
- Blocker 3 in progress (2026-10-21, customer-approved review instead of
  deferral): validator now enforces FR-2 ≥1 for ordinary cases
  (`validator_rejects_ordinary_case_without_reviewer` RED→GREEN) — the suite
  went RED on the real corpus (53 empty, all non-critical/no-absent) as the
  forcing function. Pass 1 done by a fresh-context subagent: 53/53 signed as
  `t15-reviewer`, 1 real fix (phrase-10 notes: `release` IS matched in line 6,
  note corrected), 5 honest weak-spot flags for pass 2 (en-morph-05 span vs
  heading `backoff`, mixed-06/phrase-03 unmatched terms unnoted, phrase-06
  wording, mixed-03 cross-script bridge). Verified independently: diff is
  purely mechanical + the phrase-10 fix, `fixtures_are_valid` green again.
- Blocker 3 pass 2 complete (2026-10-21, customer-ran different-model
  agent, tag `t16-reviewer`): 53/53 signed, t15 preserved, 12 notes-only
  fixes (no path/line/grade changes), gates green. Verified independently:
  diff is exactly 12 notes swaps + reviewer tags; spot-checks confirm
  (phrase-10 release-in-line-6, en-morph-05 heading-backoff flag accurate).
  Pass 2 surfaced systemic stemmer gaps (ar broken plurals, queued/queue,
  замена splits, cjk-08 split bigram) and two grade-2 disputes (ar-10,
  mixed-06) — all honestly flagged, notes record them; cases stand as
  adjudicated, engine gaps are future work (cf. issue #47 pattern).
  Pass 2 also predicted a HashMismatch red gate — refuted: the gate clones
  hashes from the baseline (`ReportMeta::from_baseline`), so notes/reviewer
  edits are quality-invisible and the gate stays green. Reviewed regen per
  FR-15 run anyway to refresh the stale `queries_hash` provenance (+0 new /
  -0 fixed, no accept needed — first real exercise of the blocker-4 guard):
  baseline diff is hash + sub-ms latency noise + timestamps only, quality
  untouched. Full suite: 524 default / 555 hybrid.
- Blocker 4 implemented as option A (2026-10-21, customer-approved):
  `check_known_growth` (pure, unit-tested: steady/healed/bootstrap pass,
  unaccepted growth fails naming the case) + `regenerate_from_fixtures`
  takes `accept_new_known`, diffs against the previous `baseline.json` and
  bails on new failures; the manual test reads
  `DOCSBASE_BENCH_ACCEPT_NEW_KNOWN=1` and prints the known-set diff always.
  FR-15 carries the technical guard. A regression can no longer be greened
  through regenerate without the explicit human accept.

- Delta 2026-10-29 (FR-22, host-speed factor) — from PR #50 CI evidence: the
  offline latency gate fired on both `linux-hybrid` and `linux-local` with
  Rrf p95 26.67 ms and 32.99 ms against a 24.74 ms budget (baseline 13.16 ms),
  and RrfRerank 27.92/28.50 ms against 25.97 ms (baseline 13.98 ms) — while
  nDCG/hit-rate deltas were exactly 0.0 for every slice. Locally the same gate
  test passes and takes 6.5 s; on the runner it takes 12.5–13 s, i.e. the host
  is ~2× slower than the one that calibrated the baseline. Fix: budget is
  `baseline_p95 × 1.5 × DOCSBASE_BENCH_LATENCY_SLACK + 5 ms` (CI sets 3.0,
  default/local 1.0), absolute 500 ms ceiling unscaled; pure function
  `latency_allowed_ms_for` + `latency_slack` with `latency_budget_math` pinning
  slack 1.0, 3.0 and the invalid-factor fallback. No baseline value changed —
  the no-regression signal is preserved (a 3× regression on CI still fails).

- Task T15: complete (2026-11-08, #69). Required offline gate now computes
  actual corpus/legacy/raw-query hashes and discovers recorded pins before
  replay; actual root-scoped legacy parity replaces copied baseline parity.
  Loaded recording pin/dim identities are checked. Recording-time aggregate
  drift is advisory in report warnings; exact content-addressed replay stays
  fail-closed. Verify (Rust 1.88.0): 7 new mutation/identity/provenance tests
  observed RED; search_bench 76 passed / 2 ignored; hybrid-remote live harness
  unit tests 6 passed / 3 ignored; fmt and all-target Clippy clean.
  Ruling: baseline raw queries_hash and vector serialized-case metadata hash
  are distinct namespaces. Existing stale aggregate is reported without
  invalidating complete vectors or regenerating any data. Production code,
  frozen inputs, ranking and budgets unchanged. Fresh reviewer: PASS/APPROVED,
  no findings. Toolchain/fmt evidence supplied separately; platform CI follows.

- Task T16: complete (2026-11-08, #73). Required gate rejects stale healed
  allowances with an explicit maintenance action, persists that action before
  failing, and keeps the exact Failure identity. Known -> healed -> reviewed
  retirement -> recurrence is covered with real gate-generated failures;
  separate config/kind/evidence cases are covered. Ordinary improvements,
  manual regeneration, current provenance/parity and known-growth guard stay
  intact. Verify (Rust 1.88.0): both new lifecycle tests observed RED;
  search_bench 78 passed / 2 ignored; full `cargo test --locked` 678 passed /
  11 ignored; shared hybrid-remote live harness 6 passed / 3 ignored; fmt and
  all-target Clippy clean. Fresh task reviewer: PASS/APPROVED, no findings.
  Ruling: healed allowances cause a maintenance failure rather than a quality
  regression; deliberate baseline review remains a human decision. No baseline
  regeneration performed. Linux verification used writable XDG/TMPDIR and
  documented shared-host latency slack=3; platform execution remains for CI.
  Ruling (T15 portability follow-up): core.autocrlf=true changed queries.json
  to 4822 CRLF lines before explicit attributes. Frozen root JSON is now
  checked out LF; the same probe returns byte-identical bytes and 0 CRLF.
  No fixture payload changed. Original T15 reviewer approved this follow-up.

- Final branch review (2026-11-08, T15/T16): converged; no Critical or
  Important findings. Independent reviewer checked both dated deltas, exact
  Failure identity, preflight/replay checks, report persistence and LF checkout.
  minor (deferred): existing required `linux` job omits the documented
  `DOCSBASE_BENCH_LATENCY_SLACK=3` used by the feature jobs. Hosted timing must
  be checked independently of the local slack=3 verification.
  minor (deferred): existing offline CI has no artifact-upload step for
  `target/search-bench/gate-report.json`. The gate persists its report locally;
  downloadable CI report publishing remains separate workflow work.

- Task T17: complete (2026-11-08, #70).
  Собран исторический union top-10 четырёх режимов: 99 уникальных фрагментов
  для hn-19/hard-07/hard-10 и контролей ar-01/hard-08/hn-22; source commit,
  corpus/queries hashes, model pins и TOKENIZER_VERSION сохранены в
  adjudication-2026-11-08-pool.json. Независимый adjudicator
  `/root/issue70_adjudicator` (tag `issue70-adjudicator`) проверил полный
  контекст до изменения qrels; его рекомендации приняты автором
  (`issue70-author`). Таблицы spans/grades и полный quality diff —
  adjudication-2026-11-08.md.
  Ruling: hn-19 index-rebuild даёт условно полезную smoke-процедуру после
  restore-triggered rebuild (85–87 + 68–70), grade 1; прежняя гипотеза автора
  об unrelated post-rebuild проверке пересмотрена. Broad queries hard-07 и
  hard-10 не задают fixed-default-only/CLI-display-only intent. Их partial
  альтернативы не являются противоположными ответами. Три случая переведены
  в multi_relevant (hard_negative 22→19, multi_relevant 18→21); контрольные
  qrels и их четыре реальные allowances сохранены.
  Verify (Rust 1.88.0): RED — HashMismatch до replay после изменения qrels;
  явный regeneration без accept-new-known — +0 новых / -5 obsolete allowances;
  GREEN — search_bench 78 passed / 2 ignored; полный suite 691 passed /
  11 ignored; fmt и all-target Clippy clean. Проверены все 772 неизменных
  ranked lists, query texts/k всех 193 cases, побайтная неизменность остальных
  187 case objects, control metrics/qrels и corpus/recordings. Baseline latency
  и index-build reference сохранены. Рост/падение quality вызваны коррекцией
  разметки, а не ranking; снижение hard-10 recall/nDCG явно принято. Новых
  provider calls, изменений production-кода, inference payloads и CI нет.
  Fresh task reviewer `/root/review_adjudication_t17`: PASS / APPROVED,
  findings: none. Shared hybrid-remote harness: 6 passed / 3 ignored.
  Финальный review ветки и hosted CI фиксируются в PR.


2026-11-08 — #72 planned: T18 absolute frozen diagnostics; T19 explicit
BEIR external runner and first real SciFact test report. #70 merged as
3503f2e. Existing proposal is the design basis; no production/CI/provider
changes or implicit baseline regeneration. License checked before download:
SciFact claims/annotations CC BY 4.0, abstracts ODC-By 1.0.

Task T18: complete (2026-11-08). RED: two assertions fail for missing
quality_diagnostics; GREEN: 80 search_bench tests passed, 2 manual ignored.
Target Clippy/fmt clean. Baseline/ranks/production unchanged. Current counts
135/141/165/183 hits, 4 separate allowances, 10 common misses documented.
Ruling: fresh reviewer /root/review_external_t18 — PASS / APPROVED,
no findings; diagnostics never participate in gate verdict.

Task T19: complete (2026-11-08). BEIR adapter, explicit offline replay,
advisory report and first SciFact test baseline: 5,183 docs, 300 evaluated,
809 explicitly excluded queries; 211 hits, 89 misses including 7 query
syntax errors. Three complete release runs have identical 300-case quality;
final report pins final harness hash. No production/frozen/CI edits or spend.
Literal-query policy separately tracked as #87; other observations and
rotation decisions documented without automatic regression-case promotion.
RED: absent runner; actual Query::Error reproduction; incomplete matched
rerank pool. GREEN after review fix: 701 tests passed, 12 ignored, 65 suites;
external 8 passed/1 manual ignored; remote harness 6 passed/3 ignored;
all-target Clippy and fmt clean. Bench provenance and gate remain green.
Ruling: fresh reviewer /root/review_external_t19 independently checked all
300 cases and qrels. One Important finding (incomplete rerank scores could
fall back to incoming order) fixed with full unique candidate coverage;
re-review ADDRESSED, no new Critical/Important findings. No deferred minors.
Final branch review and hosted CI are recorded in the PR before ready.

2026-11-08 integration: unpublished T18/T19 rebased without conflicts onto
main a293856 (#85). New complete SciFact release run on c25a8d6 preserves
all 300 per-case quality results; report engine revision/source hash now
pin this reachable task commit and updated upstream Cargo/runtime tree.
No source/CI files from #85 modified. Required cli-full verification runs
on this integrated tree; final status recorded in PR.

2026-11-08 final review fix: require Bm25 in every explicit external config
list (EXT-72-4 mandatory free minimum). A valid replay with Rrf-only first
reproduced the missing guard; validation now rejects omission. No scoring
or production changes; focused cli-full checks and all-target lint rerun.
Final report provenance is refreshed against the reachable fix commit.

2026-11-08 final verification: required integrated cli-full suite 870 passed,
19 intentionally ignored, 65 suites. After mandatory-BM25 guard: external
cli-full suite 8 passed/1 ignored; cli-full all-target Clippy and fmt clean.
Final independent reviewer /root/review_external_final (gpt-6-astra, high):
converged after its one Important BM25-minimum finding was ADDRESSED;
no new Critical/Important and no deferred minors. Fifth complete SciFact
release measurement on reachable ef96df0 preserves all 300-case quality;
final report source identity refreshed. Hosted CI status is maintained in PR.


## Delta 2026-11-11 — #87 measured explicit query-mode pair

Actual full SciFact test Syntax/Literal reports measured on clean reviewed
source/harness645485b739b042e468d006dd7288c0bb75a47e8a, Rust1.88 release/cli-full,
Linux x86_64, networknone/Bm25/cap0/spent0/requests0. Same5183docs/1109queries/
300positive IDs/raw3BLAKE3/derivedhash as historical report. Syntax summary exactly
unchanged:211hits/89misses/7errors. Literal217hits/83misses/0errors; original1280
still misses; two new misses514/551 and gains1041/1259 retained.18case metrics
changed;282identical. No tuning or frozen gate/fixtures/oldreport edits. Full
paired JSONs and interpretation: reports/scifact-query-modes-2026-11-11.md.

## Delta 2026-11-11 — T20: #71 offline preflight

Task T20: complete (offline materializer implementation). RED: real-index duplicate-body test fails
with missing materializer; GREEN:3 preflight tests passed/1 manual ignored,
search_bench80 passed/2 manual ignored; unchanged metrics_match_baseline.
Rust1.88 cli-full all-targets Clippy/fmt/diff checks clean. No production,
fixture/baseline/provider/CI changes.
Ruling: fresh task reviewer PASS / APPROVED, no findings. Clean-commit
manual artifact verification/final review/native CI remain PR delivery
close-out; #71 remains open.

T20 manual verification on clean source491a61e:81docs/327chunks/193cases,
raw84710/context111123 UTF8 bytes, unique raw/context327/327. All327
path/heading/spans/body/context records match the independent earlier audit;
all193 cases/qrels preserve existing QueryCase semantics (omitted optional
lines serializes as null). Output outside checkout, tree stays clean;
provider_requests0 and qualitynull. Final/native evidence remains in PR.

T20 final reviewer converged (source a32c27d), no findings or deferred minors;
independently checked all327 records/193 qrels and exact byte totals. Delivery
is batched with independent M5 fixture change in PR #121, as permitted for
small tasks; combined final tree gets native checks. No inference scope added.


## Delta 2026-11-11 — T21: query/document recording roles (#122)

Task T21: complete (implementation and task review). RED: real recorder with
identical document/query text called query API0times instead of1. GREEN:
version2 role-aware entries/recipes, explicit query dispatch/lookup, separate
role tables and fail-closed v2 misses. Legacy v1 retains old lookup with
unknown-role provenance warning; no frozen recordings/baseline rewritten.
Cardinality and query dim/finite/error failures preserve prior artifacts
before any publication. Existing separate vector/rerank commit phases remain;
this is not a transaction across the complete recording set.
Verify Rust1.88: default search_bench83/external10 passed,3manual ignores;
cli-full search_bench83/external10/live-unit7 passed,6manual ignores.
metrics_match_baseline unchanged; cli-full all-target Clippy, fmt and diff
checks clean. Actual OpenRouter adapter exercised with fake Transport:
search_document then search_query, distinct vectors, no network. No new
crates, production, CI or provider implementation edits; quality impact of
new recordings remains unmeasured and part of #71. Fresh task/final review
and hosted native execution evidence follow before integration.

T21 task review found one Important: manual default-free recorder would
burst193 query RPCs. RED reproduced missing free-route wait and a separate
existing PacingEmbedder role loss (query returned document vector). Fix uses
existing4s free pacing and prints planned unique-input/method-call counts
before inference, explicitly excluding provider batch splitting/retries.
PacingEmbedder now forwards inner query role with the shared pacer. No API
was invoked; re-review and updated verification follow.

Ruling: fresh task reviewer /root/review_query_roles_t21 initially CHANGES
for unpaced free queries; fix re-review ADDRESSED, no new Critical/Important
findings. No deferred minors. Updated final Rust1.88 checks: cli-full101passed
(84bench+10external+7live-unit)/6manual ignores; default94passed/3manual
ignores. All-target cli-full Clippy/fmt/diff clean. Full native/final-review
evidence follows in PR close-out before integration.

T21 final source review76dce24: requirements/code converged, no Important/
Critical findings; hosted CI pending. Its Minor timing-boundary finding is
fixed in-task: measure before first document invocation so scheduler delay
before the query cannot shorten the observed120ms interval. No deferred
minors. Focused pacing regression/lint rerun and final fix review follow.


## Delta 2026-11-11 — T22: offline candidate census (#71)

Task T22: complete (implementation and task review). RED: real indexed
candidate-census tests fail because collect_candidates is absent. GREEN:
ReplayEmbedder plus identity-capturing Reranker through real search_docs_with,
limit50 exposes the same pre-provider pool as original k≤50. Actual chunk IDs
resolve to occurrence-specific path/seq metadata; duplicate bodies retain
separate locations/context inputs and original citation spans. No independent
ranking implementation or body→context dictionary. Empty lexical observations
remain explicit; missing vectors/query/dimension mismatch fail before output.

Verify Rust1.88: representation6passed/2manual ignored on default and cli-full;
search_bench84passed/2manual ignored, unchanged gate. All-target cli-full Clippy,
fmt/diff clean. All386case/source observations validated against historical
frozen rerank pool membership/top_n, with the complete nonempty key set retained.
Source vector provenance is explicit v1-role-unknown or v2-role-aware; no new
quality, tokens/cost or context-dense candidate claims.0provider requests,
no production/dependency/CI/frozen/baseline writes. New manual export is offline
and requires clean source/outside-checkout no-clobber publication; its artifact,
fresh task/final reviews and required hosted CI follow before integration.

Ruling: fresh task reviewer /root/review_representation_census_t22 —
PASS / APPROVED, no findings or deferred minors. Manual export/full artifact
audit, final review and required native CI are integration close-out steps.

T22 clean-source manual verification0740bf1:81docs/327chunks/193cases,
386observations=364nonempty+22empty. All12553candidate occurrences exactly
match the independent T20 inventory; all193original cases/qrels preserved.
The observed nonempty query/ordered-body/top_n keys equal all364historical
rerank recordings. Raw/context maximum string sums27028/32354UTF8bytes;
not tokens/cost or future context-dense pool bounds. Artifact18629920bytes,
created outside checkout with requests0/qualitynull and explicit unknown-role
legacy provenance. Worktree remained clean. Final-source artifact identity,
fresh final review and required native checks are recorded in PR close-out.


## Delta 2026-11-11 — T23: offline factorial kernel (#71)

Task T23: complete (implementation and fresh task review). RED: run_matrix/
MatrixStages absent; real indexed tests fail compilation. GREEN: independent
raw/context document and rerank recipes execute through search_docs_with,
shared explicit-role query bank, full-membership/model/recipe temporary
vector namespaces and exact ordered rerank memo identities. Same-text roles
remain separate. Ambiguous contexts and invalid k/pins fail before stage
methods; 12 vector/query/rerank failure modes abort; no incomplete response
is cached. Mutex guards end before the injected method. Sequential test-only
kernel, not a concurrent production resource/cache contract.

Verify Rust1.88: representation12passed/2existing manual ignores on both
default and cli-full. Benchmark84passed/2manual ignores,
unchanged metrics_match_baseline. All-target cli-full Clippy/fmt/diff clean.
Six new tests cover exact recorded bytes/order/citation mapping, independent
dense/rerank effects, query/warm pool reuse, pre-method guards, empty lexical
pools and full327chunk frozen2query pilot (16observations plus warm repeats).
All execution uses fake stages. Quality/token/cost/wire requests unknown;
no API clients, live entrypoint, production/CI/dependency/frozen changes.

Ruling: fresh task reviewer /root/review_matrix_t23 initially CHANGES for
Important reranker-pin validation and Minor exact-input test assertions.
Both fixed in-task: parser checks roles/nonempty components before methods;
11invalid pin cases RED→GREEN; exact preflight inputs map through provider
score indices to original citations and recorded ordered method arguments.
Re-review ADDRESSED both; no new Critical/Important findings, no deferred
minors. Fresh final review/native CI and guarded squash integration follow.
#71 remains open for separately scoped recordings and measured quality.

### Follow-up 2026-12-19 — T27, local measurements (#71)

2026-12-19 · Task T27a: complete (local recording and replay entrypoints).
Ruling: the two-query synthetic test first failed on missing standalone RRF
controls. Both document recipes now include controls. Role, model and ordered
input mismatches fail closed in local replay. Linux cli-full representation
tests and targeted Clippy passed. The manual experiment follows separately.

Task T27a: complete (review fixes, 2026-12-19).
Ruling: check every report field after the same JSON round trip and pin
SHA-256 of the complete gzip separately. This binds all ordered scores,
including unused tails, plus provenance and citation tables. Report missing
lookup keys. New tampering regression, offline pilot replay without a
configured runtime and targeted cli-full Clippy passed.

2026-12-19 · Task T27b: complete (local #71 evaluation).
Ruling: T27a fixes re-reviewed, all addressed. New regressions cover
configuration-specific controls and the archived experiment. Pilot and full
recordings agree on both document banks, both pilot query vectors, all
12 pilot pools and 20 observations. Full replay verified 1,930 observations
with no model cache or usable runtime. The [report](reports/local-representation-2026-12-19.md)
covers all slices and the separate cosine diagnostic. Retain raw inputs.
Every variant has case regressions despite some substantial aggregate
gains. No heading penalty, cache migration, production or baseline change.
Local Linux representation tests passed in lean and cli-full builds,
including the archive check for cli-full. The independent offline benchmark
passed all 85 regular tests. Formatting and strict Clippy passed.
Ruling: fresh T27b review approved the measurements, all eleven slices,
the window budgets and the decision. This entry follows the T23 kernel
to keep the #71 measurement with its prerequisite.

## Delta 2026-11-23 — T24: live command runtime (#167)

Task T24: complete (each of the three ignored live entries builds and uses
its HTTP clients within the existing synchronous daemon command runtime).
The old blocking marker reproduced the missing-runtime admission error
from the Nov 16 and Nov 23 `bench-live` runs. With the owned bridge an
offline regression reaches Reqwest's malformed-URL validation through the
real synchronous POST adapter. Rust 1.100.0: eight tests passed with
`hybrid-remote` and with `cli-full`, with three existing manual ignores
each. Focused strict Clippy, fmt and diff checks passed. No live
measurement was dispatched. Provider quality, cost and report generation
remain to be measured by a scheduled live run.

Ruling: fresh task review flagged a potential hang caused by environmental
proxy settings in the loopback regression. The test now uses the real
request validation before any network I/O. Re-review confirmed the finding
was addressed, with no new Critical or Important findings.

## Delta 2026-12-03 — T25: OpenRouter default rotation (#214)

Task T25: complete (updated the inherited remote routes, cache-key test,
single-shot CLI probe, recorder provenance and benchmark cost estimates).
The November 30 backfill returned HTTP 410 for the embedding route. On
December 3, the old reranker had no listed endpoints. OpenRouter listed
zero-priced NVIDIA endpoints for both Nemotron 3.5 replacements. The 1B
embedder's native width is 2048. The keyed smoke now checks both embedding
roles and reranks a multilingual candidate list. The
[credentialed smoke](https://github.com/punkhomov/docsbase-memory-mcp/actions/runs/47058105423)
passed for both routes on December 3.

Ruling: retain the original model identities in the checked-in vectors,
rerank pools, baseline and T11 quality measurements. Manual recording
labels new outputs with the model that produced them. The unchanged
offline benchmark gate passed. Three focused offline regressions failed
against the old cache key, free-route price list and CLI probe role, then
passed against the updated implementations. Consumers with an explicit
retired pin can select the replacement at the original config scope.

[Failed weekly backfill](https://github.com/punkhomov/docsbase-memory-mcp/actions/runs/46485270294)
· [NVIDIA embedding API](https://build.nvidia.com/nvidia/nemotron-3_5-embed-1b/apireference)
· [OpenRouter embedding API](https://openrouter.ai/docs/api/api-reference/embeddings/submit-an-embedding-request)


Ruling: fresh review found that writing new model directories alongside
the historical pair made gate discovery ambiguous, even when reranking
failed after writing only vectors. An isolated copy of the real fixture
tree reproduced that failure. The full recorder now stages each attempt
under `target/search-bench/recordings/`, validates both identities, and
publishes the candidate pair for separate review. The regression exercises
a failed partial capture and a successful capture against the same frozen
gate inputs.

Ruling: after rotation, the frozen #71 census attempted to open rerank
scores for the runtime default. The frozen test and manual census now
verify all observed pools against the same baseline-validated rerank
fixture that supplied the report and pool-key identities. The offline
preflight still describes new inputs for the current default model pair.
The factorial matrix uses its explicitly supplied stage identities.

## 2026-12-19 — T26, разбор #48

Ruling: по FR-15 принимаем отдельную коррекцию разметки шести запросов.
В исходной выдаче первым по двум запросам о разрыве соединения был прямой
ответ, который не учитывался. Независимая проверка подтвердила его и
частичные ответы по четырём другим запросам. До обновления baseline
проверка числа попаданий Rrf воспроизвела 165 вместо 166. После правки
разметки проверка происхождения данных отклонила новый queries_hash.
Валидатор и legacy parity (12/12) прошли. Сохраняем старые измерения времени.

Ruling: [проверка 18 запросов и пересмотр оценок](quality-review-2026-12-19.md)
фиксирует исходные ранги и решения по каждому запросу.

- Для ar-04, ar-06 и ar-10 принимаем ограничение встроенного Snowball Arabic.
  Внутреннее чередование в مكاتب и دروس не сводится к удалению окончания.
  У بوابات другая основа после обработки, но ar-06 находится по السفر.
  Объединять производные по корню рискованно из-за коллизии в #47.
- Для phrase-03, ru-morph-01 и ru-morph-02 сохраняем Snowball и замену
  слова одной основой по SQ7. Добавление формы на той же позиции меняет
  смысл фраз в Tantivy. Совпадения дают merge, «чанков памяти» и «кэша»
  соответственно. Для went/go и datum/data сохраняем проверку нерегулярных
  форм без словарных исключений для отдельных примеров.
- Для cjk-08 сохраняем последовательные биграммы. Подмена отсутствующей
  последовательности совпадением отдельных частей изменила бы смысл запроса.
- По FR-26 отклоняем прежние оценки 2 для ar-10 и mixed-06. В первом нет
  данных за неделю, во втором глоссарий переводит лишь часть запроса.
  Добавлен прямой ответ про станцию. В phrase-03 нет сведений о сборках,
  в ru-morph-02 речь об удалении старого кэша. Частичные ответы получают 1.
- Для phr-13 и phr-14 учтены прямые ответы о таймаутах. Для phr-12,
  phr-17, mix-18/20/26 сохраняем разметку с учётом измеренных ограничений
  отбора и повторного ранжирования. Рецензент рекомендовал вывести phr-16
  из набора. Сохраняем его до отдельной замены с новой записью моделей,
  чтобы не удалить проверку и не изменить знаменатель в этом пересмотре.
  Аналогия с выпуском ПО не отвечает на буквальный запрос о поезде.

Явное обновление baseline без разрешения новых ошибок дало +0 новых,
−0 исправленных. Сверены все 772 списка выдачи, два повторных прогона,
метрики изменившихся случаев при k=3 и k=10 и сохранение 4 известных
ошибок. Состав срезов и 134/193 попадания во всех режимах сохранены.

Task T26: complete (101 профильная проверка, повторный офлайн-прогон,
fmt и строгий Clippy cli-full, включая artifact и perf_budget).
Ruling: независимое ревью PASS / APPROVED. Уточнено, как историческая
оценка phr-16 влияет на агрегаты. Результаты полной проверки — в PR.

2026-12-19 · Task SQ-AR: complete (#47, deliberate fix → regenerate).
Ruling: the old gate reported only the healed ar-01/Bm25 allowance. Manual
regeneration without an override retired it (+0, −1). The only rank changes
were BM25 ar-01 and ar-02 (4 → 1), and ar-05 (2 → 1). The same chunks remain
in all three lists. Arabic MRR rose from 0.55 to 0.75 and nDCG from 0.6123
to 0.7631. All 769 other lists, query judgments, provider recordings and
timing budgets are unchanged. Remaining exceptions are hard-08/Rrf and
hn-22 in both reranked modes.
