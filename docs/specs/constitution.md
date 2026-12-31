# Constitution — docsbase-memory-mcp

> Принципы проекта. Действуют для всех спеков. Меняются осознанно, а не под задачу.
> Версия: 1.3.0. Дата: 2026-10-15.
> Изменение 1.3.0: библиотечное встраивание — направление первого класса:
> `docsbase_memory` — публичный Rust-API, ядро не требует daemon/CLI;
> CLI, daemon и MCP-frontend — потребители той же библиотеки; стабильность
> API и публикация — отдельным решением (до 1.0 не обещается).
> Изменение 1.2.0: поиск — hybrid-пайплайн (ранкер + embedding + reranker) за
> флагами per-project/per-request; local-first — рекомендация, а не строгое
> правило (embedding-старт — OpenRouter; докачка моделей с HF допустима);
> 40 MiB — вес самого ПО.
> Изменение 1.1.0: платформа v1 — Linux x86_64 + Windows x64 (ADR-10 реализован,
> T38–T43); macOS out of scope. Версионирование — SemVer с `alpha`-пререлизами
> (`v0.1.0-alpha.1`); тег обязан совпадать с `version` в `Cargo.toml`.

## Платформа и язык

- Rust **nightly**, зафиксирован в `rust-toolchain.toml` (`channel = "nightly"`,
  components: rustfmt, clippy). Проверенный билд: `cargo 1.101.0-nightly (3d7cf6e93
  2026-09-25)`, `rustc 1.101.0-nightly (d080e7dff 2026-09-27)`. Edition 2024.
- Сборка: `cargo build --release`.

## Supply-chain

- **`min-publish-age` = 14 дней** (`.cargo/config.toml`):
  `[registry] global-min-publish-age = "14 days"` и
  `[resolver] incompatible-publish-age = "deny"`. Фича стабилизирована в nightly
  (проверено эмпирически 2026-09-28: `[unstable]` не требуется, слишком свежие версии
  отклоняются с `too new (published N days ago, minimum age 14 days)`).
- Точечный обход только через
  `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo update <crate> --precise <ver>`
  с обоснованием в задаче; молчаливый обход запрещён.
- Релизы — только через GitHub Releases по тегу `v*` (GitHub Flow):
  артефакты Linux + Windows + macOS aarch64, `sha256sum`, SBOM и SLSA-provenance
  (Sigstore, `actions/attest-build-provenance`). Только checksums без
  provenance — недостаточно для релиза.
- Enforcement `min-publish-age` сегодня — только локально под nightly
  (solo-режим: весь lock генерируется там; Dependabot сдержан `cooldown` +
  выключенными version-апдейтами). CI на stable ключ игнорирует — см.
  `docs/supply-chain.md`; нативный CI-гейт — после стабилизации механизма
  (~cargo 1.100).
- `Cargo.lock` коммитится; CI собирает с `--locked`.
- v1 — Linux x86_64 и Windows x64 (ADR-10 реализован: daemon + CLI + MCP,
  зелёные тесты в CI на обеих ОС). *(2026-10: macOS aarch64 добавлен —
  ADR-M2 спеки `docs/specs/macos-support`: зелёный функциональный сьют в CI,
  ad-hoc подпись релиза; Intel/universal — out of scope.)*
- Версионирование — SemVer. До стабилизации — пререлизы `0.1.0-alpha.N`;
  Git-тег `v<version>` обязан совпадать с `version` в `Cargo.toml` (проверяется в CI).
  Ломающее изменение публичных контрактов — только мажорная версия.
- Один бинарь `docsbase` на платформу: Linux x86_64 — статический
  (`+crt-static`, без динамических зависимостей); Windows x64 — `.exe`
  (статик не требуется, SDDL-ACL hardening — backlog после T43).
  40 MiB (NFR-2) — бюджет **самого ПО**; кэши моделей и индексы живут отдельно
  и в бюджет не входят.
- По умолчанию — полный офлайн: после установки ни одного сетевого запроса,
  включая телеметрию (телеметрии нет никогда). Сеть — только для явно включённых
  стадий hybrid-пайплайна (embedding через OpenRouter, докачка моделей с HF
  в локальный кэш): включается per-project (конфиг) и per-request, молчаливый
  сетевой доступ запрещён.
- Никаких внешних сервисов в рантайме по умолчанию (никаких
  Docker/Postgres/Python); внешние API — только как провайдеры hybrid-стадий
  за флагами (см. «Поиск»).

## Качество кода

- `cargo fmt` обязателен; `cargo clippy --all-targets -- -D warnings` — ноль warning.
- Lints: `unsafe_code = "warn"`, clippy `all` + `pedantic` (точечные allow — с комментарием).
- `unwrap`/`expect`/`panic!` запрещены в библиотечном коде. В `main`/CLI допустимы только
  для «непоправимых» стартовых ошибок; в тестах — свободно.
- Ошибки: `thiserror` в библиотеках, `anyhow` только на границе бинаря/CLI. Ошибки не
  теряют контекст при пересечении границ модулей.
- `unsafe` — только с `SAFETY:`-комментарием и тестом; цель — ноль `unsafe` в v1.

## Тестирование

- На каждый `FR-*` — минимум один автоматизированный тест.
- TDD при исполнении: сначала падающий тест, потом минимальный код, потом весь suite.
- Интеграционные тесты обязательны для: daemon lifecycle, admission, watcher,
  поиска (golden-запросы), MCP tools.
- «Готово» только при зелёных `cargo test` + `cargo clippy` в этом же прогоне.

## Зависимости

- Новые зависимости берутся только из таблицы «Dependencies + rationale» в `design.md`;
  крейт вне этого списка — только через ADR.
- Каждый добавленный крейт обосновывается в шапке задачи (`New crates:`).
- Версии проверяются фактически (`cargo add --dry-run` / lockfile), не по памяти.
- Embedding/LLM API-клиенты и облачные SDK — только как провайдеры
  hybrid-стадий поиска за флагами per-project/per-request (см. «Поиск»);
  дефолт — выключены, каждый такой крейт — через ADR и таблицу в `design.md`.
- Смена базового стека — только через ADR.

## Данные и совместимость

- Один canonical cache root; переключение только при остановленном демоне.
- Схема БД версионируется; несовместимое изменение on-disk формата требует миграции или
  документированной пересборки индекса.
- Один writer на индекс; запись crash-safe (WAL + lock recovery).
- Индексы — производные данные: их допустимо пересобрать из исходных `.md`.

## Поиск

- Архитектура: hybrid-пайплайн **ранкер (BM25) + embedding + reranker**.
  «Ранкер» — общее слово для lexical first-stage; BM25 включён всегда.
- Каждая ступень включается/выключается **per-project** (конфиг) и
  **per-request** (параметры запроса); дефолт — только ранкер (полный офлайн,
  действующие SC-8/offline-гейты проверяют именно его).
- Embedding-старт — через OpenRouter (API-модели, без локального веса);
  локальные модели (докачка с HF в кэш моделей) — допустимая опция.
  local-first — рекомендация, а не строгое правило.
- Reranker — поверх top-N, тоже за флагом. Fusion (RRF) с настраиваемыми
  весами; дефолты тюнятся на golden-наборе, а не вшиваются.
- Изменение скоринга/ранжирования — только с замером на golden-запросах
  (recall@k/nDCG); «улучшение» без цифр не принимается.

## Контракты и границы

- Файловые операции только внутри зарегистрированных roots; выход за root (включая
  symlink) отклоняется.
- MCP — read-only. Единственный источник истины — `.md` файлы на диске.
- Публичные контракты (MCP tools, CLI, формат конфига, socket-протокол) версионируются;
  ломающее изменение — только мажорная версия.
- **Библиотечное встраивание — направление первого класса (1.3.0).**
  `docsbase_memory` — публичный Rust-API: ядро (`index`, `store`, `vector_cache`,
  `hybrid`) используется без daemon'а и не зависит от CLI/MCP; CLI, daemon и
  MCP-frontend — потребители той же библиотеки (тесты — тоже: dogfood).
  Использование как cargo-зависимости в приложениях и пайплайнах — целевой
  сценарий наравне с бинарём. Следствия, обязательные уже сейчас:
  никакого глобального состояния (пути/конфиг передаются явно), типизированные
  ошибки (`thiserror`), тяжёлые/сетевые возможности — за feature-флагами,
  дефолтная сборка офлайн. Стабильность библиотечного API и публикация на
  crates.io semver-гарантий до 1.0 не обещают — отдельное решение (ADR) позже.

## Язык документации

- Спеки и ADR — русский; идентификаторы, код, комментарии, commit messages — английский.


## Delta 2026-11-08 — CLI packaging profile

Официальный CLI собирается с `--features cli-full` (Linux release-static alias
включает его автоматически). Cargo default=[] остаётся минимальной исходной
сборкой с прежним offline dependency gate; это отдельное понятие от состава
поставляемого CLI. Оба providers доступны в поставке, использование определяется
явной конфигурацией. Размерный бюджет 40 MiB и явное provisioning не меняются.


## Delta 2026-11-09 — C11: CI ownership and source compatibility

Поставляемый cli-full по-прежнему проходит полный required CI на Linux/macOS/
Windows; четвертый required check — docs. Эти имена уже заданы защитой main.
Дорогие проверки lean/individual/combo source builds выполняются одной job
feature-compatibility еженедельно (понедельник04:17UTC) и вручную, без PR/push
trigger. Source configurations остаются поддерживаемыми; ошибка выключенного
cfg может обнаружиться после merge, вплоть до недельного интервала. Для ранней
проверки есть manual run на ref. Дешевый default dependency-tree gate остается
required в Linux. Этот согласованный с пользователем delta заменяет прежнее
указание делать linux-local required; поведение продукта и release/perf/live
политика не меняются. Детали: ci-testing FR-35–FR-39 / SC-14.


## Delta 2026-11-11 — локальная Web-панель

По ТЗ `docs/specs/local-web/requirements.md` прежний предел 40 МиБ для
бинаря/поставки снят. Размер бинаря, встроенного frontend и архива продолжают
измеряться; новый произвольный предел не вводится. Прежние записи бюджета
выше — исторические. Ограничения RAM, очередей, IPC и поисковых операций
сохраняются. `cli-full` включает optional feature `web`; Cargo default=[]
остаётся без HTTP frontend. Rust 1.88; frontend собирается явно до Cargo.


## Delta 2026-11-12 — первый этап Rig (ADR-RIG1)

MSRV и native CI: Rust 1.97.1, по требованию rig-core 0.45.0. Пользователь
разрешил повышение MSRV. Nightly остаётся инструментом разрешения зависимостей
с 14-дневным min-publish-age; повышение MSRV не отменяет cooldown. Rig optional
только в hybrid-remote; default и локальный FastEmbed остаются без него.
Подробности: docs/specs/rig-providers/{requirements,design,tasks,progress}.md.

## Delta 2026-11-13 — stable Cargo cooldown

Supersedes the nightly/MSRV and deferred age-enforcement statements above.
Toolchain, MSRV and all CI builds use exact Rust 1.100.0 with rustfmt/Clippy.
The existing global 14-day deny policy is stable. Cargo exempts locked entries
and cannot enforce absent pubtime; the required docs CI job independently
audits all crates.io lock entries, including transitives, against publication
dates and checksums. Missing dates and unsupported external sources fail closed.
Lockfiles are regenerated from scratch with Cargo 1.100.0; no exception added.

## Delta 2026-11-24 — explicit documentation generation

`ask_docs` extends the explicit network opt-in beyond retrieval stages: a caller
provides a generation model and authorizes sending the question/read documentation
to that provider for this bounded request. The implementation stays optional under
hybrid-remote, reuses provider/execution ownership and introduces no default network
traffic. Search/index operation and their model configuration remain independent.
Contract and owner ceilings: docs/specs/ask-docs/ (ADR-ASK1).

## Delta 2026-12-31 — C18. Ручная проверка macOS

По решению владельца проекта обязательные проверки для слияния в `main` —
`docs`, `linux` и `windows`. Это заменяет требование C11 об обязательной
проверке macOS. Полный набор `cli-full` на macOS ARM64 запускается вручную
через `ci.yml`. Публикация релиза по-прежнему зависит от сборки macOS.

## Delta 2026-12-31 — прямые и транзитивные зависимости Rust

В разделе «Зависимости» согласование, ADR, таблица в `design.md` и запись
`New crates:` относятся к новым прямым зависимостям. Это включает переход
от транзитивной зависимости к прямой. Новые транзитивные крейты перечисляем
и анализируем вместе с изменением `Cargo.lock`. Отдельное согласование и ADR
для них не требуются. Проверка источников, контрольных сумм и возраста
охватывает весь lock-файл.
