# Дизайн компонентной конфигурации

2026-11-09, CF0 / [requirements](requirements.md). Это целевые интерфейсы,
не существующий API. Runtime внедряется задачами [tasks.md](tasks.md).

## Ограничения и архитектура

- Rust 1.88; Linux/macOS/Windows; поставка cli-full, Cargo default offline.
- Новых crates нет; serde/toml, blake3, rusqlite, Tokio уже используются.
- Production `unwrap/expect/panic!` запрещены; baseline не перегенерируется.
- Публичные v1 CLI/config/IPC contracts сохраняются; breaking change требует major.
- Мержит человек; CF0 не меняет runtime, defaults, файлы конфигурации или индексы.

```mermaid
flowchart LR
  B[Bootstrap paths and capabilities] --> L[Read source layers]
  L --> R[Typed composition resolver]
  S[Component settings specs] --> R
  R --> E[Immutable effective settings and provenance]
  E --> P[Change planner]
  F[Read-only artifact and runtime facts] --> P
  D[Artifact dependency descriptors] --> P
  P --> C[CLI consent policy]
  C --> A[Prepare and publish coordinator]
  A --> X[Runtime consumers with explicit settings]
  A --> G[Artifact generations and leases]
```

Resolver и planner — чистые относительно состояния операции (FR-2/3/9/12).
Сборка provider/model, eviction, opening/migrating DB и downloads принадлежат
prepare/apply, а не `defaults`, `validate` или `impact`.

## ADR-CFG-1: typed composition вместо универсального dynamic registry

| Вариант | Выигрыш | Цена / решение |
|---|---|---|
| Один большой `Config` с алгоритмическими ветками | Мало wiring | Центр знает правила каждого cache; отвергнут |
| Typed component specs + явная composition | Проверяемые типы, locality, feature gating | Один список секций в root; выбран |
| Type-erased `dyn ConfigSpec` / derive-codegen | Динамическое расширение | Any/downcasts или macro machinery без текущего consumer; отложен |

Composition root **может** импортировать типы секций и регистрировать descriptors.
Он **не может** проверять ANN M/eviction, рассчитывать provider defaults или
вызывать специальные `invalidate_ann` по имени ключа. Такие правила у owner.

Проспективная структура:

| Файл | Ответственность |
|---|---|
| `src/config/schema.rs` | SourceId, FieldOrigin, PatchValue, shared spec contract и neutral ArtifactId/ArtifactFacts/ComponentImpact DTO (CF1) |
| `src/config/resolve.rs` | Загрузка слоёв, typed composition, effective view |
| `src/config/bootstrap.rs` | Явные paths, legacy env overrides, capabilities |
| `src/config/change.rs` | Planner/action graph, ChangePlan, grants и coordinator interfaces (CF4); использует shared DTO из schema |
| `src/store/settings.rs` | DB/pool settings и validation |
| `src/hybrid/dense_settings.rs` | Dense/query-cache resource policy |
| `src/hybrid/ann_settings.rs` | Construction/search policies и graph identity |
| `src/hybrid/local_settings.rs` | Ungated scalar settings локального provider |
| `src/watch/settings.rs`, `src/index/settings.rs` | Watch/index владельцы правил |
| `src/daemon/settings.rs`, `src/ipc/settings.rs` | Daemon resources и transport |

Локальные settings ungated, даже если `local.rs` feature-gated. Их описание не
импортирует fastembed/ORT. Существующий registry `hybrid::provider::Provider`
остаётся владельцем provider records; второй независимый registry не создаётся.

### Контракт (FR-2/3/7/9)

Эскиз фиксирует границу, а не обязательные derive/macro реализации:

```rust,ignore
trait SettingsSpec {
    type Patch;
    type Settings; // complete, no absence-as-default, no runtime handles
    type Defaults; // immutable owner catalog, including explicit legacy templates
    fn defaults(ctx: &DefaultsContext) -> Self::Defaults;
    fn initial(defaults: &Self::Defaults) -> Self::Settings;
    fn overlay(base: &mut Self::Settings, patch: Self::Patch,
               defaults: &Self::Defaults, origins: &mut Provenance) -> Result<()>;
    fn validate(settings: &Self::Settings, caps: &Capabilities) -> Result<()>;
    fn impact(old: Option<&Self::Settings>, next: &Self::Settings,
              facts: &ArtifactFacts) -> Result<ComponentImpact>;
}
```

`PatchValue<T> = Inherit | Set(T) | Disable` для семантически optional секций;
scalar patch использует отсутствие/Set. TOML не имеет null: отключение — явный
`enabled=false`, никогда `None` после десериализации как неоднозначный reset.
Списки заменяются целиком, если конкретный owner не объявил другую операцию.
`Settings` не реализует implicit construction через `Default`; defaults остаются
у spec и вызываются только resolver-ом. `ArtifactId`, `ArtifactFacts` и
`ComponentImpact` — neutral data-only DTO из `config/schema.rs`, вводятся вместе
с trait в CF1. Они не открывают storage и не выполняют планирование; получение
facts, построение action graph и `ChangePlan` появляются в CF4. `impact` возвращает
локальные требования пригодности/действия; coordinator объединяет их с artifact edges.

`DefaultsContext` содержит capabilities/доступные CPU и OS facts, но не env reads,
filesystem I/O или provider credentials. `defaults` каждого spec вызывается один
раз на resolution; результат — immutable owner catalog. `initial` выбирает обычный
baseline, а каждый `overlay` получает тот же каталог для явных legacy resets.
Например, HybridDefaults содержит отдельные disabled, enabled-shortcut и table-base
шаблоны, а не одну конфигурацию, у которой меняют только `enabled`.
Runtime constructors требуют `&ResolvedSettings` и явные dependencies. Старые
публичные constructors сохраняются deprecated adapters к общему standalone
resolver; все production callsites переводятся на explicit-settings путь.
В adapter нет второй реализации defaults или чтения TOML. Пока adapter используется
в рабочем пути, adoption соответствующего компонента не считается завершённым.

## Bootstrap, layering и scopes (FR-3–FR-8)

1. Управляющая граница разрешает config/cache/data roots по явным аргументам,
   `DOCSBASE_*_DIR`, затем OS directories. Файл внутри config root не выбирает
   root, необходимый для собственного чтения. Смена canonical cache root требует
   остановленного daemon, как сейчас.
2. Читаются bounded raw global/project sources; legacy env overrides перечислены
   в [inventory](settings-inventory.md), не применяется общий env-to-any-key mapper.
3. Resolver получает defaults владельцев и складывает typed patches по precedence.
   `ORT_DYLIB_PATH` сохраняет существующую provider-specific precedence; это
   явный bootstrap override с provenance, не env read внутри inference.
4. Полная validation и capability check предшествуют construction. Проверка наличия
   secret/модели с I/O — отдельный admission/prepare, не pure schema validation.
5. Разделяются `ResolvedDaemon`, `ResolvedProject`, `ResolvedProvider`; runtime
   получает только нужную секцию. Provenance хранит source/path/key, секретное
   значение заменяется credential handle. В fingerprints не входит даже secret hash.

Dependency env `TOKIO_WORKER_THREADS`, `RAYON_NUM_THREADS`/`RAYON_RS_NUM_CPUS` и
`TOKENIZERS_PARALLELISM` захватываются bootstrap до workers. Не выполняется
`set_var` при запросах/reload. Tokio получает explicit builder values; Rayon —
owned pool, когда adapter это поддерживает; process-global tokenizer setting
применяется один раз. Его изменение требует restart, а не per-project override.
Invalid legacy env диагностируется до вызова dependency, которая иначе может panic.

Проектная секция с новым daemon-scoped ключом — ошибка, а не ignore. Один pool,
semaphore, query-cache budget и счётчик живых builds принадлежат daemon/model owner,
не создаются заново на каждый проект или запрос. Project может выбрать model,
ranking, chunking/ANN policy и разрешённую квоту с отдельной семантикой.

### ADR-CFG-2: версия конфигурации и legacy vector budget

Отсутствующий `config_version` означает **v1**; `config_version=2` вводится только
в owning implementation task. Версия задаётся в каждом файле независимо.
V1-слой переводится в legacy whole-value `hybrid` replace-patch, v2 — в field-wise
patch. Поэтому global-v1 + project-v2 сохраняет неуказанные global поля, а
project-v1 намеренно заменяет `hybrid` целиком даже поверх global-v2. Owner один раз
разрешает три immutable hybrid templates: disabled (`enabled=false`, embedding/reranker
отсутствуют), enabled-shortcut (`enabled=true`, обе default stages), table-base
(`enabled=true`, stages отсутствуют до явно присутствующих sections). Во всех трёх
ranking/cache имеют прежние defaults. Bool shorthand в обеих версиях сбрасывает
всю hybrid-секцию к соответствующему disabled или enabled-shortcut шаблону;
это не переключение одного bool в прежнем или disabled baseline. V1 table replace
начинается с table-base; v2 field-wise table patch наследует отсутствующие поля.
Неуказанные настройки остальных секций наследуются. Неизвестная версия отклоняется.

| Входной слой | Результат после resolution |
|---|---|
| `hybrid = true` в v1 или v2 | Обе default stages включены; прежние model/window/cache не наследуются |
| `hybrid = false` в v1 или v2 | Hybrid выключен, обе stage sections отсутствуют, прочие hybrid defaults сброшены |
| V1 project содержит только `[hybrid.cache] max_bytes=K` | Table-base: enabled=true, обе stages отсутствуют, cache=K |
| Global задаёт stages A/B, v2 project меняет только cache=K | Stages A/B и остальные неуказанные поля наследуются, cache=K |

CF3 производит только pure `MigrationDraft`: source-to-source diff и конфликты
scope/версий, без `ChangePlan` и записи файлов. `config migrate --to 2` как
read-only CLI с объединёнными source diff и state plan вводится в CF4 после planner;
запись принятой migration через consent/apply — CF5. Обычный startup файлы не
переписывает. Для v1 project с
legacy `[hybrid.cache].max_bytes` нельзя автоматически выбрать global cap:
одна физическая `vectors.db` содержит общие content-addressed entries, а текущая
eviction policy прикладывается разными callers. Это **не** готовая project quota.

Решение: v1 resource behavior сохраняется в помеченном legacy adapter до explicit
migration; новые строгие shared-resource guarantees к нему не приписываются.
V2 global `vector_cache.max_bytes` принадлежит одному store owner; project quotas
не входят в первую v2. Migration всех зарегистрированных legacy projects формирует
список значений/конфликтов; оператор явно задаёт global cap либо принимает показанное
предложение `max(legacy budgets)` с влиянием на диск. Непринятый конфликт блокирует
только migration, не меняет работоспособный v1. Неактивные/внешние проектные конфиги
не считаются автоматически обследованными; при первом открытии старого проекта
обнаруживается legacy scope, не перенастраивается уже работающий v2 store.

Нельзя запускать один общий vector store одновременно через strict-v2 и старый
v1-evictor: переход storage owner является daemon-wide, под exclusive admission.
Совместимость v1 обеспечивается legacy mode всего store; v2 migration включает
явное разрешение registry conflicts. Автоматический dual-mode здесь отвергнут.

## План, policy и ошибки (FR-9–FR-14)

`ArtifactId` включает kind/project/model/generation; runtime resources имеют
отдельные IDs. `ComponentImpact` содержит `requires`, `produces`, action kind,
reasons, relevant fingerprints и cost classes. Action DAG строится по
[state-dependencies](state-dependencies.md); циклы/неподдерживаемые комбинации
дают error до apply. Нельзя объединить `Evict` и `DeleteStore` только по имени cache.

`ChangePlan` включает `plan_version=1`, источник input revisions, observed artifact
IDs/provenance, intended outputs, действия в topological order, reuse, peak-space
оценку и permissions. `plan_id` — digest canonical non-secret payload; не токен
авторизации. Канонизация: stable field names/order, integer durations/bytes,
помеченные enum values и domain-separated blake3. Старые/unknown fingerprint
versions не сравниваются как одинаковые.

| Интерфейс CF4/CF5 | Поведение |
|---|---|
| `docsbase config` | Прежний effective v1 output |
| `docsbase config effective --format=json` | Новый versioned view с origins/units/scope/capability |
| `docsbase config plan [--format=json] [--check]` | Read-only plan; --check даёт code3 при нужном изменении |
| `docsbase config migrate --to 2` | CF4: read-only source diff + state plan из MigrationDraft; запись только через CF5 apply/consent |
| `docsbase serve --on-invalidation=prompt\|apply\|fail` | CLI policy до запуска service loop |
| `--allow-remote`, `--allow-downloads`, `--allow-destructive` | Отдельные opt-in grants для нового apply path |

Коды нового policy path: **0** success/no changes, **3** required change при fail,
**4** stale plan, **5** missing consent/grant или недоступный online apply. Обычные
legacy errors остаются **1**. Старые scripts не получают новые коды без нового
command/flag/schema contract. Если нужно требующее consent изменение, explicit
`prompt` без TTY даёт code5 до применения; с TTY показывает план и запрашивает
необходимые grants. Bare `apply` разрешает локальную пересборку производных данных,
не remote calls/downloads/необратимые миграции.

Default выбирается явно на управляющей границе. V1 без новых policy flags сохраняет
legacy startup behavior и code1 для обычных ошибок. На новом v2/policy path
отсутствующая policy означает `Auto`: resolver один раз использует переданные
`EntrypointFacts { mode, is_tty }`. Direct interactive CLI с TTY получает `prompt`;
non-TTY CLI, service, MCP и autostart получают `fail`, даже если service унаследовал
TTY. Explicit `--on-invalidation` заменяет Auto; runtime получает уже resolved policy.
При required change resolved fail возвращает code3, explicit prompt без TTY — code5.
Если нужны только разрешённая runtime/cache initialization и нет consent-requiring
действий, результат — code0 для всех этих путей. Service/MCP loop не спрашивает:
даже explicit prompt исполняется только управляющим CLI до service startup;
неинтерактивная граница без такого CLI при нужном consent возвращает code5.

На новом v2/policy path первый runtime/cache creation без потери данных — обычная
инициализация, не prompt. Для отсутствующего обязательного индекса возвращается
существующий index-needed hint; явный `index` остаётся управляющей операцией. Autostart/MCP допускает только
runtime init и создание disposable caches; reindex/re-embed/миграция требует
управляющего CLI. В daemon/MCP stdin вопросы никогда не появляются. Существующая
явная opt-in hybrid search/index policy не получает новый prompt на каждый запрос.

Dry-run не вызывает `Db::open` (там WAL/migrations) или operational
`Db::open_readonly` / `Db::open_readonly_with_settings`: нынешний read-only helper
при schema mismatch вызывает `conflict::record` и пишет conflict log. CF2 вводит
отдельный `Db::inspect_readonly(cache, settings) -> Result<ArtifactFacts>` без
диагностического writer/sink. Missing/schema mismatch возвращаются как facts;
обычные operational readers сохраняют прежнюю диагностику/admission behavior.
Inspector не создаёт DB/directories, WAL/SHM sidecars, markers, locks или conflict
logs. Если получить достоверные facts без записи нельзя, возвращает Unknown/blocked,
а не включает immutable=1 поверх active/WAL-bearing DB с потерей committed WAL. CF4 использует
только этот inspector и аналогичные no-write artifact readers, не model constructors,
`ensure_daemon`, project-open/backfill или mutating cache convenience helpers.
Regression `plan_schema_mismatch_does_not_write_conflict` сравнивает полный filesystem
snapshot до/после plan, включая conflict log и sidecars; отдельный WAL/missing-sidecar
case доказывает no-write или явный inspection-unavailable без игнорирования committed
WAL. Missing state → Missing facts.
Первый offline apply требует остановленного daemon. Online facts/apply вводятся
отдельно: read-only inspection без project-open side effects, negotiated IPC
extension, revision tokens. Unsupported daemon → Unknown/blocked-online, не
предположение, что active config равен TOML. Startup fail проверяется до создания
admission/state files; apply повторно проверяет inputs после взятия writer lease.

## Публикация, ресурсы и минимальный путь к #66 (FR-15–FR-17)

#76 уже даёт immutable config/stages pair и rejection stale lazy work. Его Arc
identity — только process-local runtime revision, не persisted fingerprint.
`PreparedChange` дополнительно несёт ожидаемые artifact/generation revisions.
Изменившийся writer/config revision делает plan stale (code4); новый worker
не переименовывает старый результат поверх нового pointer.

CF1/CF2 дают #66 typed bootstrap/store settings и явное read-connection ownership.
Начальный новый `store.read_pool_max_connections=4` — консервативный bounded default,
а не throughput/SLA обещание; control resources резервируются в дизайне #66/#79.
Сохраняются metadata busy timeouts: write-open30s, read-only5s (нынешний
rusqlite default5000ms, который CF2 передаёт явно). Acquisition ограничивается
переданным request deadline, а не ещё одним скрытым wait default. Остальная #78
не является условием устранения общего DB guard.

#66 определяет короткие prepare/read phases и bounded materialized candidate data;
ни DB guard, ни metadata transaction не переживают provider wait. До полноценного
generation publication можно явно reject/retry search проекта во время mutating
index phase. Это ограничение записывается в #66/#79, не маскируется как serving
старого snapshot: нынешние mark_pending/Tantivy commit/SQLite commit раздельны.
Control/другие проекты не сериализуются глобальным DB mutex из-за remote stage.

Полная FR-15/16 требует shadow artifacts и versioned metadata вместе с generation
pointer. Её storage design — CF10, generation apply/recovery — CF11: descriptor
manifest сам по себе не делает живые SQLite rows immutable. Prepared generations
строятся вне publish lock; короткая атомарная pointer publication выполняется лишь
после durable готовности всех required artifacts. Если in-place migration неизбежна,
plan требует maintenance/exclusive mode и recovery journal/backup; `apply` без
destructive grant её не выполняет. Эта ветка не обещает concurrent readers.

После публикации old generations/ANN/model handles живут по leases/Arc до последнего
reader; их bytes и builds продолжают учитываться. При shrink admission новых работ
ограничивается сразу, существующие drain; если нельзя уложиться без потери пригодного
state или превышения peak budget — prepare отклоняется, старое состояние остаётся.
Abort ожидания `spawn_blocking` не означает, что worker остановлен.

## Тестирование, риски и альтернативы

Матрица в [tasks](tasks.md): default/override → настоящий consumer; v1/v2 mixed
merge; global/project conflicts; secret redaction; no-write plan; fail/no-TTY/grants;
relevant/irrelevant fingerprints; interrupted apply; stale worker; active-reader
reclaim/accounting на трёх ОС. Golden baseline не меняется от переноса settings.
Windows `BlockingStream::set_*_timeout` сейчас no-op: новое effective capability
не заявляет enforcement до реального adapter/deadline теста (#79/#81).

Отвергнуты: whole-config hash (лишние rebuild + secret coupling), неограниченный
`on_change` callback (нет transitive order), prompt внутри daemon (зависание MCP),
`Db::open` в plan/per-query (writes/migrations), один новый async mutex на весь
search (сохраняет сериализацию), массовый первый refactor (пересечения #61/#67/#68).
Риски: v1/v2 coexistence усложняет adapters; staging требует peak disk/RAM; local
instance maps пока process-wide и могут удерживать старые модели. Owning tasks
покрывают reclamation; одна смена cache key не объявляется освобождением памяти.

## Delta 2026-11-09 — CF1: typed foundation и v1 adapters

CF1 вводит pure `Resolution<S>` с одним owner catalog на resolution. Применение
patch выполняется на staging clone settings/provenance; ошибка не меняет builder.
`finish` проверяет полный результат и возвращает immutable `Resolved<T>`. Новый
`SettingsSpec::fields()` агрегирует owner descriptors без копирования их key names
в composition; `FIELDS` остаётся обычным каталогом одного owner. `impact` пока
возвращает только data-only local runtime comparison, без fallible inspection,
artifact invalidation, action graph или apply. Они остаются CF4 и owner adoption.

Legacy `HybridCfg` сохраняет `Default` как compatibility surface; новые
`DbSettings`, `ReadPoolSettings`, `DenseSettings` implicit `Default` не имеют.
Гибридный owner catalog и raw optional patches находятся в `hybrid/config.rs`,
рядом с существующими provider-aware resolver functions. Это расширение списка
файлов CF1 необходимо, чтобы parsing defaults не оставались у общего loader.
Три reset profiles отдельны: disabled, enabled-shortcut с обеими default stages,
и table-base enabled=true без stages. Ни deep merge, ни v2 merge не включены.
Provider-dependent model/dimension rules выполняются на resolution, без runtime,
credential lookup, проверки model files или provisioning. Сохранена конкретная v1
feature policy: ungated provider records разбираются независимо от build features.
Scalar resolution OpenRouter stages также возможен feature-off; их runtime
capability admission выполняется при construction. Fastembed stages уже на
resolution возвращают Admission при отсутствии `hybrid-local`, как в legacy path;
проверка наличия runtime/model files остаётся отдельной от pure resolution.

Typed explicit-path `resolve::{global_from,load_from,for_project}` сохраняет реальные
source paths. Global validation остаётся до project overlay: project не исправляет
невалидный global. `Config` методы возвращают legacy owned data из этого пути.
`Config::for_project(&Config, root)` помечает исходную часть `ProvidedSnapshot`,
поскольку plain `Config` не содержит происхождение; путь с `Resolved<Config>` его
сохраняет. Whole-value hybrid reset помечает всю заменённую группу источником reset,
включая template values и исчезнувшие stages. `Config::default` и `with_overrides`
остаются deterministic/infallible, без env/home lookup; CLI legacy overrides
проверяются только последующим explicit `validate`, как раньше.

Bootstrap использует injectable whitelist lookup и явные CPU/entrypoint facts.
Захватываются только `DOCSBASE_CACHE_DIR`, `DOCSBASE_CONFIG_DIR`, `DOCSBASE_DATA_DIR`,
`DOCSBASE_DAEMON_EXE`, `ORT_DYLIB_PATH`, `TOKIO_WORKER_THREADS`, `RAYON_NUM_THREADS`,
`RAYON_RS_NUM_CPUS`, `TOKENIZERS_PARALLELISM`. Неиспользуемый Rayon fallback не
читается. Tokio zero/invalid становится Admission без raw value до runtime;
Rayon zero выбирает CPU, invalid пробует deprecated fallback, tokenizer сохраняет
legacy false spellings и true для прочих значений. Credential env не запрашивается.
Этот новый capture API ещё не заменяет process/runtime bootstrap consumers (CF13).
Явные `Config::load_from` paths не начинают неявно читать process environment.

Db/read-pool/dense patches пока доступны только typed API. TOML `store`, `read_pool`,
`dense` по-прежнему отклоняются, пока CF2/CF6/#66 не дадут реальные consumers.
Db owner отклоняет busy timeout > SQLite signed-millisecond bound до panic внутри
rusqlite; zero timeout допустим. Dense values равны текущему `DenseCacheLimits` и
query-cache policy; zero disk budget/backoff и прочие legacy zero limits не получают
новых запретов. Scope daemon здесь описывает policy общего DenseCache instance;
`vector_cache_max_bytes` остаётся legacy fallback, а project hybrid cache policy
сохраняется. Это не вводит strict-v2 global vector-store quota или новую eviction
семантику. Runtime defaults пока остаются в старых consumers до CF2/CF6; CF1 не
объявляет эти budgets настраиваемыми для production процесса и не закрывает #78.

## Delta 2026-11-10 — CF2 implementation slice

1. `Db::open_with_settings` и `open_readonly_with_settings` принимают обязательный
   `&Resolved<DbSettings>`. До любого filesystem action выполняется pure DbSpec
   validation: generic `Resolved<T>` сам по себе не доказывает, что именно DbSpec
   проверял импортированный snapshot. Db хранит immutable policy для дальнейшей
   явной передачи. Writer задаёт свой busy timeout и WAL attempts/delay; prepared
   readonly задаёт отдельный timeout, не включает WAL и не мигрирует. Operational
   mismatch сохраняет прежние admission/conflict diagnostics.
2. Один standalone resolver в store/settings используется только composition
   boundaries и compatibility wrappers; в нём нет второй копии defaults. CLI run
   передаёт policy direct index/search/status/uninstall/serve, lifecycle — Shared,
   Shared — background jobs/ANN/watchers. Дополнительные with-settings входы
   сохраняют старые source signatures; production не вызывает старые adapters.
   Deprecation пока documentary: массовые Rust `#[deprecated]` warnings в старых
   fixtures не вводятся; финальный adapter audit остаётся CF14. TOML activation
   отложена явно, а не превращена в ignored section; прежние unknown-key errors
   сохраняются. Полный BootstrapContext/env adoption остаётся CF13.
3. WAL negotiation выделяет private wait seam: production передаёт thread::sleep,
   тест держит настоящий SQLite lock и освобождает его на заданном retry. Проверяются
   число attempts и переданная Duration; wall-clock latency не является контрактом.
4. `inspect_readonly` не вызывает никакой SQLite constructor или diagnostic sink.
   ArtifactId `metadata_db_schema` имеет opaque identity
   `sqlite-schema-v1:<user_version>:<schema_cookie>` только при стабильном валидном
   main header и отсутствии recovery sidecars до/после чтения. Это observed schema
   identity, не proof наличия таблиц/согласованности content rows. Header size100,
   magic и offsets user_version/schema_cookie — фиксированный SQLite file format,
   не resource defaults. Изменение/ошибка/неоднозначность → Unknown без identity;
   main absent + sidecars → NeedsRecovery, полностью absent → Missing. File-open
   остаётся read-only; inspector не создаёт cache/locks/logs/sidecars. Symlink main
   не обходится. Concurrent изменения после observation проверяет CF11; слабое
   наблюдение не объявляется full generation snapshot.

Challenge/rulings: operational readonly может создавать WAL/SHM, поэтому он не
подходит planner-у. Sidecar existence check перед SQLite open оставляет TOCTOU;
immutable=1 на active/WAL DB может скрыть committed WAL и запрещён. Custom VFS,
новый global lock protocol или копирование большой DB ради inspection расширяли
бы scope/unsafe/dependencies и не нужны для bounded schema facts. Консервативный
Unknown допустим, если стабильное наблюдение невозможно. Schema mismatch — facts,
а не вызов conflict::record; Query-ready проверка остаётся отдельной.

## Delta 2026-11-10 — #66 S1 prepared reader adoption

ReadPoolSpec теперь потребляется startup pool `store::read_pool::ReadPool`: ровно
resolved max_connections operational readonly handles, без query-time opens или
миграций. CLI передаёт DbSettings + ReadPoolSettings явно через lifecycle/Shared;
старые public signatures — compatibility adapters. Owner default4 не дублируется.
Acquire получает абсолютный deadline caller, собственного wait default нет.
S1 не меняет dispatcher/search concurrency: short phases/snapshot/singleflight
принадлежат оставшимся task #66. TOML activation остаётся CF3/CF5. Детали и
acceptance: `../search-concurrency/{requirements,design,tasks}.md`, S1/SC-1.

## Delta 2026-11-11 — CF3 source planning boundary

CF3 реализует pure SourceLayer/preview и MigrationDraft из caller-supplied
текстов и явной registry inventory. Обычный Config loader остаётся v1; preview
показывает, что operational v2 ждёт CF5/CF7. Это позволяет проверить mixed
version resolution/migration, не запускать legacy evictor под новым названием.

V2 hybrid table наследует поля, включая enabled. Stage table включает/обновляет
стадию; false отключает; true у stage отклоняется (empty table — явное включение).
У существующей стадии provider/model/dimensions наследуются по полям: смена
provider сама не подменяет model/dimensions. Новая стадия получает default в
owner resolution. Bool hybrid reset сохраняет CF1 templates и их provenance.

Пример ADR-CFG-2 с project-v2 hybrid.cache superseded: ресурс принадлежит global
vector_cache.max_bytes, поэтому пример partial merge теперь reranker.window.
V2 hybrid.cache запрещён. Legacy project override поверх global2 отражается
как scope conflict в preview; это не разрешение mixed runtime store modes.

Migration получает inspected loaded/missing состояния для явного списка
зарегистрированных config paths. Необследованные paths блокируют full draft.
max(legacy effective budgets) только предложен; UseBytes/AcceptSuggestedMaximum
передаются явно. Canonical TOML proposal показывает before/after/hash и потерю
comments/formatting; запись отсутствует. V1 table replacement materializes
текущие defaults/отсутствующие stages, bool остаётся bool, v2 patches сохраняются.
Все proposed sources повторно разрешаются с проверкой non-resource equivalence;
изменение shared budget показано отдельно. Migration не доказывает artifact
readiness или возможность apply, которыми владеют CF4/CF5/CF7/CF11.


CF3 budget survey clarification (2026-11-11): при global-v1 учитываются effective
legacy budgets всех обследованных проектов. При global-v2 уже выбранный global
cap действует для отсутствующих/v2/reset источников; explicit legacy project
cache override остаётся отдельным конфликтующим наблюдением. Неиспользуемый
legacy default не увеличивает suggested maximum. Ошибки preview сохраняют
категорию слоя (base/hybrid/effective), но не включают исходные значения; обычные
v1 runtime diagnostics не меняются.

CF3 review delta (2026-11-11): strict-v2 preview после legacy-compatible layering
переносит provenance с hybrid.cache.max_bytes на owner descriptor
vector_cache.max_bytes (Scope::Daemon, Unit::Bytes). V1 preview сохраняет прежние
key/scope. Значение пока проецируется в compatibility Config.hybrid_cfg.cache;
это source review DTO, а не новый operational loader. Descriptor живёт у
vector_cache, runtime ownership/evictor не меняются до CF7.

## Delta 2026-11-12 — CF4a source effective view

CF4 делится на проверяемые deliverables: первым поставляется effective view
по [cf4a-plan.md](cf4a-plan.md). Он принимает уже разрешённые данные и соединяет
owner-provided values с настоящим provenance; defaults не вычисляет повторно.
Provider registry даёт capability/safe configuration projection без runtime
construction или probing. Это сохраняет single-registry boundary для #128.

JSON version1 явно обозначает source_resolution и live_runtime_observed=false:
текущие файлы не доказывают snapshot работающего демона. Прежний bare config
output не меняется. CLI читает v1 как раньше; pure view может отображать CF3 v2
preview с его глобальным resource key, но не заявляет operational adoption.

Остальные части CF4 (action graph/state-plan/registry observations/migration CLI)
идут отдельно. Ограничения настоящего inspector и inventory перечислены в
[cf4-investigation.md](cf4-investigation.md); ни одна из них не маскируется
под готовность индекса или implicit recovery.

## Delta 2026-11-12 — CF4b compiler and owner boundaries

`ResourceId` разделяет Runtime/Artifact/Source. `Observation` различает Missing,
Unknown, NeedsRecovery, KnownIdentity и SuppliedSourceRevision. Последнее —
exact-byte stale token из CF3, не filesystem identity и не semantic fingerprint
provider/credentials. Canonical body включает plan_version=1, sorted observations,
DAG-ordered actions, unchanged_observations, required_grants и blockers. Plan ID:
BLAKE3 derive-key domain `docsbase.change-plan.v1` над serde JSON body; внешнее
поле plan_id исключено из digest, но входит в итоговый byte budget.

Compiler (`config/change/compile.rs`) не знает правил Search/Db/migration.
BTreeMap задаёт один action/observation на resource; reasons/dependencies union
и сортируются один раз после accumulation. Kahn traversal с ordered ready set
отклоняет cycles/missing dependencies без recursion. Конфликтующие core effects,
outputs, grants или observations отвергаются. Evict/DeleteStore/Rebuild не
схлопываются. Streaming input admission происходит до cloning/indexing; raw
limits учитывают duplicates. Output отдельно должен помещаться в тот же явно
переданный byte cap. Logical metadata size не является точной оценкой RSS.

SearchSpec и DbSpec владеют policy fingerprint/impact; compiler получает готовые
assessments. Db duration encoding сохраняет seconds+nanos. Runtime old policy
предоставлен caller: live daemon не опрашивается. `store/plan.rs` распознаёт только
canonical `sqlite-schema-v1:<version>:<cookie>` для `metadata_db_schema`:
current version → unchanged **header**, older → blocked MigrateSchema,
future/unknown format → blocker. Missing → InitializeStore, recovery evidence →
RecoverStore без обещания schema результата. Store initialization не требует
Destructive; schema migration/recovery требуют conservative Destructive grant.

MigrationDraft projection не переносит raw source values в plan. Public draft
проверяется на version/cap/source byte limits и exact-before hash. Все source
rewrites зависят от strict shared-store adoption; selected cap виден числом bytes.
Даже уже canonical v2 files не доказывают store adoption. Incomplete drafts
возвращают blockers без source actions; full source proposal остаётся в CF3 DTO.
`runtime_activation_available` не может включить отсутствующий executor.

В CF4b нет executor registry: каждое действие автоматически получает
ExecutorUnavailable. Предыдущие sketches `ComponentImpact` не заменяются огромным
trait: сохраняется локальный enum CF1 и добавлены конкретные owner assessments.
Расширение artifact IDs до model/generation, active revisions, CLI plan/migrate,
полный registry survey, risk/cost/space estimates и actual apply принадлежат
следующим slices. Нынешний формат нельзя подавать будущему executor без проверки
версии и свежести; plan_id сам по себе не authorization.

CF4b review correction: Source resource JSON представляет paths последовательностью
лексических components (включая parsed Windows prefix). Это совпадает с PathBuf
Eq/Ord: repeated separators/interior `.` не меняют ID при перестановке входов;
`..` и verbatim semantics сохраняются, filesystem canonicalization не вызывается.
Все occurrences (observations/actions/dependencies/blockers) используют один
serializer. Отдельно сумма raw encoded path bytes должна укладываться в
max_metadata_bytes до cloning: длинные последовательности separators не обходят
лимит через компактное canonical JSON. SourceId serialization вне plans не меняется.

## Delta 2026-11-12 — CF4c1: native lease and registry rows

Контракт и FFI rationale: [cf4c1-plan.md](cf4c1-plan.md),
[cf4c1-safety.md](cf4c1-safety.md); rejected alternatives и реальные probes —
[cf4c-investigation.md](cf4c-investigation.md).

`store::registry_inspect::inspect_registry` принимает Resolved<DbSettings> и
InspectionLimits. Metadata-only preflight отличает missing/nonregular/sidecars,
не открывая raw DB descriptor. Private immutable connection открывает native
READWRITE file без CREATE и берёт SHARED→EXCLUSIVE через его xLock до SQL.
NOFOLLOW, escaped URI (включая slash), recognized unix/win32, namespace/sidecar
rechecks ограничивают поддерживаемый путь. Connection drop освобождает partial
locks через SQLite bookkeeping; дополнительных handles/VFS registrations нет.

После lease: explicit LENGTH/cache limits, mmap off, user_version и
`SELECT id, canonical_root FROM projects ORDER BY rowid LIMIT ?1` (count+1).
Borrowed text проверяется до копирования; бюджет включает UTF-8 cache/root bytes,
4 bytes schema,8 bytes/id. revision-v1 domain binds context/schema/ordered rows.
Quiescence обязательна: live WAL и recovery не читаются main-only shortcut.
Native Windows file/parent rename guarantee проверяется его CI, не Unix mock.

Один same-process raw open/close может снять POSIX locks любой SQLite connection.
Поэтому прежний Db::inspect_readonly здесь не переиспользуется. Его независимый
дефект отслеживается в #133 и требует отдельного исправления; safety boundary предполагает cooperating
SQLite access, без raw writes/descriptor closes мимо native VFS bookkeeping.

CF4c1 review correction: `unix` проверяется также по pinned concrete methods
(iVersion>=2, non-null xShmMap: только posixIoMethods у bundled Unix tables).
Unsupported tables отвергаются до xLock, сам xShmMap не вызывается. Directory-only
canonicalization допускает symlink ancestors, final recheck связывает alias с
тем же каталогом; DB entry остаётся NOFOLLOW. Подробное source/test evidence —
в дополнении safety note.

CF4c1 final-review delta: Win32 HAS_MOVED=NOTFOUND теперь недостаточен. Borrowed
WIN32_GET_HANDLE сверяется через platform::fs::native_file_matches_path с ожидаемым
canonical directory/DB entry; normalized DOS filename должен совпасть, buffer
bounded expected path length. Нет дополнительного File handle/close/ownership
transfer. Это закрывает preflight→open symlink substitution до immutable SQL.
Windows native retries описаны в safety note; observer не меняет global AV_RETRY.

## Delta 2026-11-12 — I133 schema observation через native lease

Header inspector переиспользует store-private `registry_inspect::lease` без
дублирования FFI или переноса публичного API. `LockedConnection::header` вызывает
проверенный xRead на том же leased native file: writable buffer100bytes, offset0,
синхронный callback; raw pointer не покидает scope. SQLite SQL/schema parser не
вызывается. std metadata calls не открывают DB descriptor и безопасны для locks.

Два header reads и metadata size/mtime comparisons сохраняются; namespace/sidecar
checks и повторное разрешение cache directory выполняются до публикации facts.
Busy/unsupported/invalid observation даёт Unknown; missing/recovery logic прежняя.
Private lease требует достаточных прав для native exclusivity; отсутствие такой
возможности не запускает raw-file fallback. Mutation fixture в unit test пишет
header напрямую, поскольку cooperating SQL mutation теперь блокируется; отдельные
external-process tests доказывают настоящий lock protocol, включая CF4c1 lease.
План и acceptance: [issue133-plan.md](issue133-plan.md).

## Delta 2026-11-12 — CF4c2 observation boundary

`config::observe` owns bounded filesystem survey and a safe migration envelope;
CF3 remains pure and CF4b retains executor blocking. See [cf4c2-plan.md](cf4c2-plan.md)
for limits, source handling, output contract and deliberate alternatives. Missing
global defaults are synthetic only within CF3; actual precondition is Missing.
Observed states replace supplied-text preconditions only after matching the exact
source revision. All source inputs, registry and selected roots enter envelope
identity. Raw source edits are discarded after safe projection; no public raw
export/apply API. Future execution must revalidate complete inputs and serialize
publication; this read-only survey cannot authorize later writes.

## Delta 2026-11-13 — CF6a query-cache policy

Use the existing DenseSpec catalog and project QueryCacheSettings into the shared
QueryCache resource. Its immutable limits travel with entries, eviction order and
query singleflight across sharing_query_cache. CLI → direct search / lifecycle →
Shared passes explicit complete policy; checked constructors validate before
resource creation. Legacy signatures resolve owner defaults at compatibility
boundaries. No duplicate SettingsSpec or default source is introduced.
See [cf6a-plan.md](cf6a-plan.md). Vector payload bytes remain the cache accounting
unit, without claiming coverage of external Arc holders or allocator/key overhead.

## Delta 2026-11-13 — CF6b dense resource propagation

DenseCacheLimits projects DenseSettings; its compatibility Default reads only
DenseSpec. Daemon and direct CLI receive one owner-resolved dense/query policy.
Legacy Config vector budget is composed explicitly at the same boundary and still
overrides the dense-path fallback; project budgets retain their existing precedence.
Shared passes its actual immutable limits to sync/backfill helpers without another
settings lookup or lock. A common pure eligibility predicate gates both ANN builder
and backfill pins; live reservation/accounting remains the existing separate gate.
Unrepresentable graph-plus-row peak arithmetic rejects admission even with a
maximum explicit cap. Pin admission and renewal use chunk rows, including repeated hashes. This corrects
temporary pins for below-threshold corpora and premature unpinning of eligible
duplicate corpora. No live settings publication or strict-store semantics implied.
See [cf6b-plan.md](cf6b-plan.md).


## Delta 2026-11-13 — CF6c: владение сроками жизни

AnnLifetimes — проверенный immutable value в DenseSettings/DenseCacheLimits:
закрытые Duration-поля и fallible constructor сохраняют инварианты даже при
передаче raw limits в прежние infallible constructors. Defaults определены один
раз в DenseSpec. Partial typed patches создают новый value перед transactional
публикацией resolution; provenance остаётся отдельным для каждого поля. Второй
settings catalog и дополнительный lock не нужны.

Существующие CLI/lifecycle/Shared пути передают полный policy; production sync
уже использует реальные DenseCacheLimits. Jobs берут оттуда pin TTL для первого
pin и продления. Status передаёт outcome TTL в явную монотонную проверку AnnOutcome;
старый helper сохраняется как default adapter. Новый stale reason — описательный
текст, без смены state names/protocol. Домены времени прежние: wall-clock seconds
для сохранённых leases, Instant для наблюдений. Live revocation или изменение
artifact identities этой задачей не предоставляются.


## Delta 2026-11-13 — CF7a: policy owner и native lifetime

`vector_cache::settings` — единственный каталог VectorStoreSpec. CacheLimits::default
проецирует его прежние limits; descriptor source preview ссылается на того же owner.
Constructor принимает полный VectorStoreSettings и валидирует его перед I/O.
`VectorStore::acquire(root, settings)` возвращает cloneable Arc-owner;
`connect()` создаёт отдельную SQLite connection без per-connection overrides.
Политика и saturating atomic LRU clock живут в owner, а не process-global registry.
Начальный MAX(used_at) читается под exclusive mode lease. Между операциями owner
не удерживает SQL transaction; краткая immediate reservation упорядочивает touch/write
и выдачу recency. Пропуски clock при rollback допустимы; identities не меняются.

Постоянный `vectors.lock` использует stable std::fs::File locks без unsafe/new crate.
Каждый legacy constructor получает shared lease, strict acquire — exclusive; конфликт
даёт Admission до SQLite. Native guard создаётся только после успешного try-lock;
failed probes не вызывают unlock. Guard при Drop явно unlock-ит приобретённый lock,
затем закрывает file: transient fork-inherited descriptor иначе способен задержать
release до exec. SQLite field объявлен перед guard, поэтому закрывается первым.
Failed initialization освобождает lease. Root canonicalization объединяет aliases.
Не unlink/replace lockfile при release; его наличие само по себе не означает owner.

Strict put+evict и unpin+evict — одна immediate transaction; error откатывает весь
набор. Legacy mutation/zero-cap semantics остаются прежними. Pin identities и
временное превышение caps leased rows сохранены. Eviction учитывает vector BLOB bytes,
не физический SQLite/WAL size, allocator или resident copies. Shared policy не равна
жёсткой физической квоте. Нет одного mutex вокруг общей connection.

Это cooperative lifetime exclusion, не persisted mode/ACL. Старые binaries, raw SQL,
external cache/lock replacement не участвуют. Пока guard жив, strict/legacy не могут
сосуществовать; после последнего release mode не закреплён на диске. Будущие CF5/CF7
должны интегрировать owner во все daemon/dense/jobs/coverage/streaming consumers,
quiescence, recovery и migration consent до включения v2. Первый slice не снимает
strict_store_adoption_unavailable/executor_unavailable из migration plan.

## Delta 2026-11-13 — CF7b: source и consumer lifetime

VectorCacheSource хранит Legacy(CacheLimits) либо Owned(VectorStore). Owned root
проверяется canonicalize без создания другого каталога. Dense immutable owner
клонируется в worker snapshots и sharing_query_cache; strict cold keys/metadata
сравниваются canonical, legacy raw identity прежняя. Source-taking jobs не читают
config и используют те же embedding/pin/coverage core operations, что adapters.
Search full/scoped/streaming paths используют source и проверяют root до provider.
Project-budget setter становится fallible: Owned отказывает до runtime publication.
Library signature experimental; stable CLI/MCP/file/IPC не меняются. Startup factory,
sync/status composition и persisted adoption следуют отдельно по CF5/CF7.

## Delta 2026-11-13 — CF7c1: prepared index embedding

IndexEmbedding<'a> заимствует source и Option<&dyn Embedder>. Владелец composition
отвечает за соответствие embedder/config snapshot, как в explicit search adapters;
None — явное решение, не fallback после ошибки. Lifetime source удерживает strict
owner весь синхронный job. Новые run_full_with_embedding и
run_incremental_with_embedding проверяют root до чтения metadata/markers.
Crate-private checked variant передаёт тот же stale gate через recreated-index
full fallback. Существующие APIs выбирают configured callback jobs::embed_texts;
prepared APIs — jobs::embed_texts_from. Общие full/incremental/finish cores
принимают FnOnce(&Path,&[String])->Result<u64>; algorithm не дублируется и не
содержит optional legacy fallback. Marker/provider/commit порядок прежний.
Это additive embedded API adoption; production daemon/sync/watcher будут явно
собирать coherent context следующим slice. V2/migration activation отсутствует.

## Delta 2026-11-13 — CF7c2: captured sync context

Новые tools *_with_vectors принимают Config + HybridStages + VectorCacheSource
и explicit DB/dense policies; embedding decision authoritative в supplied stages.
Root проверяется для index cache и Db.cache_root до writes/lease/index open.
Private callback cores объединяют status/writer lease, child-connection setup и
persistent terminal jobs со старыми compatibility APIs. Реальный index body —
CF7c1 prepared path; полный backfill — jobs::embed_project_chunks_from с тем же
source/ANN policy и ranking. SQL не удерживается через provider work.
Shared::vector_source_for клонирует Owned либо проецирует complete legacy limits
из captured Config. Map нового reload не меняет budget старой job. Runtime stages
из project_runtime согласованы с Config Arc; spawn держит обе Arc и source до конца.
Sync_start освобождает shared Db guard до model construction; stage failure не
создаёт queued job. Auto-index после регистрации получает runtime через authority
и повторно проверяет auto_index, не меняет project budget вне slot mutex. Status,
panel_projects и schedule_backfill читают coverage через тот же source без model
construction. Direct CLI использует уже существующий startup from_config result.
Legacy wrappers сохраняют старый lazy resolve и errors; startup остаётся legacy.
Watcher dynamic config/retry и strict activation — отдельные последующие slices.

## Delta 2026-11-13 — CF7c3: watcher snapshot ownership

WatchRuntime содержит Config Arc, HybridStages Arc и VectorCacheSource; Prepared
variant WatchContext хранит одну Arc этого набора. Configured variant сохраняет
старую конфигурационную lazy path. Один slot принадлежит producer и consumer;
producer получает config через общий private spawn_watcher_using, consumer
клонирует целый context для каждой writer-lease attempt. Общий run_batch_using
сохраняет status/schema check, raw-path refilter и pre-marker stale gate. Prepared
path использует run_incremental_checked_with_embedding; same_revision сравнивает
runtime Arc целиком, а не только Config. Recovery не меняет source/stages.
ensure_with_runtime/revise_with_runtime проверяют cache affinity до ресурсов/
замены. Старый revise отказывает для prepared mode вместо сброса owner.
Consumer держит dependencies до конца batch, включая provider error/retry, без
slot guard/SQL transaction через provider. Уже admitted bytes остаются captured.
Shared::ensure_watcher готовит coherent runtime до reload mutex, затем проверяет
config revision под authority и при изменении повторяет capture. Создание watcher
сериализовано с reload без удержания state lock через provider. Reload проверяет
source до публикации и всегда заменяет весь watcher context, включая Config-equal
reopen с новым provider instance/credentials; native resource failure
остаётся warning. start_watchers сначала получает список и освобождает Db guard.
План: [cf7c3-plan.md](cf7c3-plan.md). Strict startup/adoption остаются CF5/CF7.

## Delta 2026-11-13 — CF5a consent boundary

`config::policy::resolve(PolicyMode, Option<InvalidationPolicy>, EntrypointFacts)`
returns Legacy or an immutable ResolvedPolicy. Auto disappears before consumption;
no ambient terminal/environment reads occur. Legacy is selected only for v1 with
no explicit new policy. Apply permits a non-TTY controlling CLI, while Prompt
requires its TTY. Non-CLI loops cannot consent to rebuilds under either policy.

ConsentReview::compile delegates to the bounded canonical compiler and privately
owns its ChangePlan. evaluate returns ConsentSatisfied, PromptRequired or Refused,
not Ready/Applied. Routine no-grant runtime init/reconfiguration requires matching
Runtime resource and Missing/KnownIdentity observation; InitializeStore requires
Artifact+Missing. All other actions require consent. Observation lookup uses the
compiler's sorted resources, O(actions×log observations), with no extra index.

Fail refuses required changes with3 before grants are considered. Apply requires
all declared permission classes. PromptRequest is constructible only by a direct
CLI+TTY decision; its answer binds the displayed plan ID, explicit acceptance and
union of separately supplied grants. Refusals use4 for stale identity and5 for
missing control/TTY/grants or a declined answer. Receipts expose only revalidation
against a newly compiled ConsentReview, not mutable plan access or execution.

This is the consent gate alone: canonical IDs are not authorization tokens and
receipt equality does not observe the filesystem. All planner blockers, including
ExecutorUnavailable and StrictStoreAdoptionUnavailable, stay intact even when
consent is satisfied. The future executor must reobserve actual state under its
own admission, check receipt identity, execution capability and blockers, and
follow recovery/publication rules. No CLI flags/apply/write or strict startup is
introduced. Detailed implementation boundary: [cf5a-plan.md](cf5a-plan.md).

## Delta 2026-11-13 — CF5b0 source-backed recovery direction

[Adoption/recovery investigation](adoption-recovery.md) selects stopped maintenance
and a separate private SQLite control journal for initial source/store adoption.
It inventories actual admission gaps and separates journal, source replacement,
strict mode publication and consumer startup. It records primary OS/SQLite sources,
unknown/corrupt-state refusals, sensitive before-image handling and native failure
cases. Exact SQL/control-state/namespace/lease/durability contract is the CF5b1 gate;
this investigation cannot authorize implementation or activate file-v2 on its own.
Data generation apply remains CF10/CF11; consent remains CF5a's separate gate.

## Delta 2026-11-13 — CF5b1 exact stopped-control contract

[control-contract.md](control-contract.md) and [schema1](control-state-v1.sql)
specify permanent namespace evidence separate from disposable stores, full policy
and before/after journal, terminal strict mode, explicit recovery and a shared
session acquired before config capture. Existing admission/project/vector/config
locks alone cannot exclude a direct caller carrying an older captured Config.
The contract therefore requires all constructors/child handles to retain the
session; it is not implemented by this design PR. An isolated existing-dependency
[experiment](experiments/control-journal.md) checks real Linux process/SQLite/lock
behavior; its limits and later platform/product gates are explicit. Initial
maintenance supports one installation domain per source set, with existing
canonical roots; external editors, old binaries and independent installations
are not claimed to be coordinated by path comparison or PID probes.

CF5b1 replaces CF5b0's preliminary SQL registry-transaction requirement with a
retained no-write native SQLite reservation from the existing inspector. A real
WAL experiment showed BEGIN IMMEDIATE creates sidecars before stale validation;
it cannot satisfy the coordination-only allowlist. The native lease admits only
sidecar-free quiescent stores and is retained through bounded local publication.
No operational Db open, migration/recovery or second POSIX DB descriptor is used.

## Delta 2026-11-13 — CF5b2a native source evidence

[Source-publication research](source-publication.md) and its isolated existing-libc
experiment distinguish actual rename/metadata/flush/process behavior from future
product guarantees. Selected direction is private same-volume stage, admitted full
native metadata, native replacement and separately verified parent durability;
in-place overwrite and metadata-blind rename are rejected. Missing-target
no-replace and post-attempt inspection remain distinct cases. Research schema1
must be extended with bounded attribute/stage evidence before an executor; exact
platform implementation and native three-OS acceptance remain CF5b2b/c gates.

## Delta 2026-11-13 — IO1 для серверной готовности

Последний outcome хранится в projects row с отдельным monotonic attempt ID.
Indexing cores инвалидируют proof до работы и атомарно публикуют outcome/status
по окончании, не удерживая SQL transaction через walk/provider/Tantivy. Existing
writer lease остаётся authority. Projection проверяет root/recipe/schema/attempt/
generation и crash markers; FullSurvey/errors0 — единственное initial completeness
evidence. Subset не наследует полноту. DB3 additive migration сохраняет project
stamp2→3 без rebuild; absent legacy outcome остаётся unknown. Детали и проверка:
[index-outcome-plan.md](index-outcome-plan.md). Это prerequisite #79, а не CF11.

## Delta 2026-11-24 — CF10, смена поколения индекса

Полная замена строит отдельную пару SQLite/Tantivy проекта. Реестр
публикует её одним обновлением head после seal. Обычный инкремент
продолжает использовать короткую границу чтения текущей пары. Вытесненные
ресурсы остаются доступными прежним держателям до освобождения leases.
Схема, идентичность, нативные барьеры и crash matrix описаны в
[storage-publication.md](storage-publication.md).

## Delta 2026-11-24 — project index binding

The legacy reader binds the registered project and nonnegative content
revision under its existing project lease. Initial search and refill derive
the Tantivy directory from the binding and the metadata reader's cache root.
The SQL transaction and pooled reader end before Tantivy opens. The project
lease spans both operations. Dense metadata and search payload compare the
same binding on later leases. Website readiness uses the first observed
binding for Tantivy health and compares a second fresh observation before
reporting status. The health probe opens segment and store components under
the existing project lease. It leaves the Tantivy metadata lock file alone.

This carries the legacy content revision through the existing wire and
cache interfaces. The registry head, installation epoch and generation
layout enter through this boundary in the next CF11a task.

## Delta 2026-11-24 — CF8a search-only owner and compatibility

[CF8a plan](cf8a-plan.md) records the pinned HNSW beam-promotion/allocation evidence,
qualified policy domain, private checked settings, project provenance and additive
built/loaded search API. Existing search resolves owner defaults without per-query
provenance allocations; its historical high-fetch soft cap is documented. Explicit
admission prevents dependency promotion above the chosen max, while visited/candidate
storage and graph residency remain separate resource concerns. No persistence,
graph recipe, embedding/query cache identity, daemon or source-format change.

## Delta 2026-11-24 — CF12a, владение окном debounce

`WatchSpec` разрешает таймеры из глобального файла и файла проекта v2.
Producer фиксирует разрешённые таймеры на первом событии пачки и ограничивает
каждое ожидание её остатком. Следующая пачка читает новый снимок.
При сбросе используется актуальный фильтр проекта согласно OQ-6. Смена окна
не пересоздаёт watcher и сохраняет постановку событий в очередь.

## Delta 2026-11-24 — CF5b2b read-side identity

The dry-run retains the first file handle across a second no-follow open. The
[publication contract](source-publication.md) defines the evidence, its limits,
and the distinction between the version 2 observation and a durable journal.

## Delta 2026-11-24 — CF8b: политика обхода в снимке поиска

`ann.search` накладывается через AnnSearchSpec. При явно заданной таблице
согласованный снимок проекта передаёт политику и стадийные дескрипторы одному
запросу. Прямой CLI и демон используют общий путь выбора кандидатов. Размер
окна выше `ef_max` направляется на существующий потоковый точный поиск и
отображается как `exact-fallback`. Смена одной политики обхода сохраняет
резидентный граф и ключи дампов; модификации остальных настроек сохраняют
прежние условия сброса. При отсутствующей таблице остаётся прежнее поведение.

## Delta 2026-11-24 — CF5b2b: журнал замены

[Протокол журнала](stage-journal.md) задаёт формат 2 для новой БД, правила хранения
ID при применении и восстановлении, кодирование базовых атрибутов и запрос чтения.
Там же указаны границы проверенных атрибутов и условия будущего допуска к записи.

## Delta 2026-11-24 — persisted generation catalog

Registry schema v5 defines a singleton format and epoch, one active head per
project and one staging record per project. Deferred foreign keys bind the
head to the active phase in both directions. The stopped transition installs
the schema, epoch, and legacy head rows in one transaction. `projects` keeps
its existing index-format stamp independently of the registry version.

The existing no-write registry inspector can observe a prepared v5 file.
It retains the project inventory and hashes the epoch, active generation
IDs, layout and seal digests into `registry-v2`. It scans active rows through
the format's partial index, bounded by the admitted project count. The head is structural
state. Metadata content revisions and segment health still require a
read of the selected generation. Existing v4 observations keep their
`registry-v1` identity. The operational CLI and daemon continue to open v4
until local metadata binding, publication and recovery are connected.

## Delta 2026-11-24 — общий профиль метаданных конфига

Наблюдатель и проверка журнала используют один кодировщик в платформенном модуле.
Он берёт уже полученные метаданные открытого файла. В предусловие
`observed-source-v2` входят тег профиля, ID тома и объекта, фиксированные байты
атрибутов и ревизия TOML. Формы JSON, графа действий и контрольной БД сохраняются.
Сравнение двух открытий проверяет атрибуты вместе с ID; ограничения независимого
наблюдения файлов остаются в силе.

## Delta 2026-11-24 — принадлежность и публикация рецепта нарезки

`ChunkSpec` разрешает `index.chunk.max_chars` и `overlap_chars` отдельно.
Проверенная геометрия передаётся в подготовку полного и инкрементального
индекса. Обе операции проверяют рецепт вместе с хешем и frontmatter. SQLite
записывает рецепт в той же транзакции, что и документ, чанки и поколение, под
существующим протоколом writer/recovery. Рецепт включает версию сплиттера,
предел и overlap. Схема 4 оставляет прежние чанки на месте. Отсутствие рецепта требует
пересчёта при следующей индексации. Новый сплиттер сохраняет дефолты
1500/150 и обрезает overlap на границе пропущенного диапазона.

После изменения настроек явный полный sync приводит весь индекс к новому
рецепту. Watcher обновляет только обработанные документы. Готовность Website
требует полного прохода текущего рецепта. Для поискового штрафа сохраняется исторический порог 1650. Он покрывает
всю поддерживаемую геометрию прозы и одинаково оценивает атомарные блоки
при любом рецепте.

## Delta 2026-11-24 — запуск из вручную заданного v2

Обычная загрузка и захваченный снимок запуска используют один разбор v2
и те же правила наложения, что и планировщик. Глобальное разрешение получает
политику от `VectorStoreSpec`. Демон удерживает общий `VectorStore` через
`DenseCache`; его задачи индексации, поиска и наблюдения используют того же
владельца. Прямые CLI index/search самостоятельно берут тот же эксклюзивный
lease на свой срок жизни. При работающем демоне `sync` использует его ресурс,
в том числе при начальной индексации ещё не зарегистрированного проекта.
Переход между версиями требует перезапуска. Текущий v2 в файле не даёт
разрешения на автоматическую перезапись других конфигов. Журнал остаётся
основой для будущей команды переноса при остановленных потребителях.

## Delta 2026-11-24 — CF7: разрешённая политика общего кеша

VectorStoreSpec проверяет поля файла v2. Операционная загрузка и предпросмотр
включают одно типизированное значение и его происхождение. При прямом запуске
и старте демона существующий владелец принимает указанное ограничение записей
и окно ожидания SQLite для всех своих соединений. Глобальные правки вступают в
силу после перезапуска. Планировщик вносит изменение в одну запись таблицы,
затем перепроверяет целую политику.

## Delta 2026-11-24 — проверка кандидата редактора v2

Редактор собирает кандидат с прежними несвязанными ключами, сохраняет
частичные таблицы, а при замене булева сокращения материализует его значения.
Кандидат проходит операционное разрешение v2 без открытия кеша или создания
стадий. При записи слияние и разрешение повторяются с актуальным файлом под
существующей блокировкой.

## Delta 2026-11-24 — CF9b, веса полей BM25

I09 принадлежит `LexicalSpec` в лексическом индексе. `Config` разрешает
глобальный и проектный v2 patch до запуска. Поиск передаёт политику
в Tantivy parser, а повторная выборка использует захваченную копию весов.
Автономные библиотечные вызовы сохраняют прежние defaults. Веса меняют
query scoring поверх активного поколения. Они не входят в dense identity.

Tantivy использует 32-битную арифметику score. Исходные веса валидируются до
сужения, а значения, которые parser округляет к единице, отображаются
как 1.0. Для syntax с `^` проверяется конечность вложенного множителя
до поиска. Сборщик дополнительно проверяет возвращённые scores.

## Delta 2026-11-24 — подключённая индексация CLI

Обработка активной задачи уточнена в разделе connected Index admission ниже.

CLI ведёт `index_project` на том же соединении, где согласован v2. Сессия
без привязки к проекту удерживает демон между опросами. Перед новой задачей
CLI передаёт явный запрос на перечитывание проектного конфига. При равной валидной конфигурации
оба запроса сохраняют один снимок и могут ждать один job. Если задача уже выполняется, CLI
ждёт её терминального результата в исходном бюджете.
Ошибки подключённого пути запрещают повтор через второй локальный writer.
Shared возвращает CLI счётчики индекса, Website фиксирует обновление через sync.

## Delta 2026-11-24 — connected Index admission

The explicit refresh route checks active work at discovery, under the
configuration publication lease and in the transaction that admits the
new job. A refusal preserves the existing job row. The command holds the
settings and stages returned by its refresh. A superseded revision requests
a retry before entering the job. Equivalent resolutions can still reuse
the same immutable settings before either job is admitted.
The existing wire format carries the typed admission error.

## Delta 2026-11-24 — создание нового явного v2

CLI-редакторы начинают новый глобальный документ с общим заголовком v2.
Реальная запись повторяет чтение и создание кандидата под действующей
блокировкой. Существующие документы сохраняют собственную версию.
Режим при отсутствии файла переключается после проверки лексического
запуска без создания базы векторов и CLI index с живым демоном.

Для alpha принят простой переход для старого проекта без глобального файла.
При локальном `hybrid.cache.max_bytes` прежнее поведение сохраняется с явным
неверсионированным глобальным файлом. При выборе v2 бюджет переносится вручную
в глобальный `vector_cache.max_bytes`. CLI подсказывает перезапуск после
первого сохранения v2 поставщиком.

## Delta 2026-11-24 — владение до открытия базы

Операционная композиция v2 удерживает mode lease до завершения потребителей.
Первое векторное соединение инициализирует SQLite и общий LRU счётчик из
сохранённых строк. Конкурирующие соединения публикуют один счётчик и получают
его до доступа к строкам. Лексическому CLI и демону достаточно права владения,
поэтому они открывают только индекс документов.

## Delta 2026-11-24 — дефолты v2 для запуска CLI

Отсутствие глобального файла разрешает политику через VectorStoreSpec с
происхождением Defaults. CLI и launch выбирают ее только после наблюдения
отсутствия источника. Существующий файл с ошибкой сохраняет диагностический
контракт соответствующего запуска. Совместимые библиотечные конструкторы
используют v1 по умолчанию для отсутствующего файла. Загрузчики файлов
Config используют операционный выбор версии. Запущенные через CLI фронтенды
сверяют версию демона до открытия проекта.

## Delta 2026-11-24 — CF8: идентичность построения графа

AnnBuildSpec владеет проверяемыми настройками. Каждый построенный или загруженный
граф хранит свой рецепт. Формат HNSW остаётся прежним. Имя слота альтернативного
рецепта включает версию и два параметра. Для исходного рецепта применяется
историческое имя. Проверяемые поля метаданных и загруженный граф должны совпасть.
Число слоёв определяется форматом дампа. [Границы и этапы](cf8-build-plan.md).

## Delta 2026-11-24 — CF8: рецепт графа в рабочем снимке

Снимки DenseCache для поиска, sync, watch и фонового построения используют
значение AnnBuildSpec из согласованного конфига. Файловые слоты, резидентная
запись и объединение холодных запросов сверяют рецепт отдельно от
embedding-модели. После перезагрузки старая сборка остаётся в общем счётчике
до освобождения данных. Результат публикуется в памяти только через прежнюю
проверку совпадения объекта текущей сборки, дополненную рецептом.
Диск учитывается по всем вариантам. В процессе один AnnStore защищает
каждый слот с начала публикации или чтения до освобождения загруженного
графа. Очистка проверяет удержание под общей блокировкой для конкретного
удаления. Перебор файлов проходит вне блокировки. Защищённые слоты могут
занимать больше дискового лимита. Согласованная публикация поколений SQLite
и Tantivy и их восстановление относятся к CF11. [Измерения допуска](cf8-build-plan.md).

Один слот допускает либо одного builder, либо читателей. Builder удерживает
слот до загрузки дампа, затем передаёт право чтения загруженному графу. При
переключении рецептов A → B → A повторный запрос дождётся прежнего слота через
временный точный поиск. Перед mmap и heap загрузка резервирует оценку вместе
с активными сборками и удерживаемыми исходными строками. Публикация переводит
резерв в учёт резидентного графа.

## Delta 2026-11-24 — inspect the selected project index

The quiescent storage inspector resolves one project from the protected
registry, then takes the existing project read lease. A v5 selection also
holds the selected generation's existing read lease. Observation requires
both leases during the metadata and Tantivy reads. All admissions refuse
contention immediately, including the native SQLite file leases.

A legacy selection reads `projects.index_generation` in the registry. A local
selection derives `metadata.db` and `tantivy/` from the registered project and
active generation IDs. It checks the bounded `seal.json` against the active
head's BLAKE3 digest of the persisted bytes. Local SQLite uses metadata schema
v1 with a singleton `generation_state` row. Project ID, generation ID and
nonnegative revision must agree with the selection. Pending metadata, recovery
sidecars, missing components or a mismatched seal make the observation
unavailable. The result carries the epoch, generation ID and revision after
checking Tantivy's readable segment and store components, including term
positions required by phrase search. Under the existing leases, the stopped
observer requires ordinary single-link files for coordination, the seal,
local metadata and the flat Tantivy directory. It applies the existing state
byte limit to each buffered Tantivy manifest and tokenizer stamp. Segment
contents keep Tantivy's mmap behavior. These checks assume cooperating
writers during the observation.

This is the shared storage boundary for the stopped path. Staging verifies
complete seal contents separately. Live search and generation publication
require the later reader pool and publication steps.

## Delta 2026-11-25 — CF9, настройки лексического коллектора

`LexicalSpec` разрешает веса полей, множитель штрафа и размеры окна одним
снимком. Настройки попадают в read handle прямого поиска, демона и
контекст refill. Начальное окно сохраняет формулу
`max(limit * multiplier, limit + additive)`. Рост окна ограничен числом
документов Tantivy и выполняется только пока невидимый raw score может
побить текущий итоговый top-k. Множитель штрафа в диапазоне (0, 1] сохраняет
эту верхнюю границу. Политика поиска применяется к сохранённой длине чанка
и использует совместимый порог 1650 символов. Начальные значения и
идентичности артефактов сохраняются.

## Delta 2026-11-25 — CF11b, подготовка и отмена лексического поколения

Сборщик под `.prepare.lock` резервирует номер для конкретной эпохи,
проекта, исходного head и плана. Точный маркер намерения сохраняется в
родительской папке до создания каталога. Маркер владельца внутри каталога
проверяется и синхронизируется до создания писателей. Повтор после остановки
между этими записями разрешён для пустой папки или точного префикса маркера
без иных файлов. Неполный родительский маркер можно снять при отсутствующем
каталоге. Оба будущих имени проверяются в транзакции резерва. Коллизия
продвигает последовательность ID без записи незаконченной сборки.
Зарезервированная отмена должна завершиться до следующей сборки проекта.
Обычная Markdown-индексация создаёт
локальную SQLite и Tantivy. Пара остаётся в фазе `building`. Для
приёмки чанков SQLite выдаёт упорядоченный набор составных ID под
явным байтовым лимитом. Tantivy потоково читает свой store и сверяет
полноту, уникальность, документ и наличие позиций. Проверка законченной
пары измеряет логический размер и сравнивает его с резервом. Контроль
пикового размера во время записи относится к допуску публикации.

Поиск незаконченной попытки возвращает её ID по эпохе, проекту и плану.
На остановленном кеше SQLite может восстановить обычные односсылочные
sidecar-файлы перед чтением последней зафиксированной фазы.
Отмена работает с точным ID, эпохой и планом. Она удерживает `.prepare.lock`
и исключает читателей поколения. После проверки ownership и известных
файлов SQLite фиксирует `reclaiming`. Удаление payload синхронизируется до
удаления маркера. После удаления каталога синхронизируется родитель.
Только затем SQLite удаляет строку и снимает резерв. Пустая папка без
маркера допускает повтор операции только из `reclaiming`. Активный head
сохраняется при каждой фазе. Windows пока возвращает отказ для отмены,
пока для неё не подтверждён барьер сохранения имён на диске. Обычный
`FlushFileBuffers` на handle файла подтверждает буферы файла. Windows
документирует flush всего тома для процесса с правами администратора.
[Microsoft FlushFileBuffers](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-flushfilebuffers)

## Delta 2026-11-25 — I11, конфигурация слияния рангов

`[rrf]` разрешается независимо от включения hybrid и передаётся запросу в
том же снимке, что lexical settings. Вес умножает вклад своего списка.
Сумма весов с дефолтами равна двум для сохранения исходной шкалы
выдачи. При минимальном допустимом знаменателе два
вклада даже для максимальных конечных весов не переполняют f32.
Исторический tie-break при равных итоговых score сохраняется. Скопированное
значение повторно используется при refill. BM25, векторы и ANN от этих
настроек не зависят. [OpenSearch RRF](https://docs.opensearch.org/latest/vector-search/ai-search/hybrid-search/rrf/)

## Delta 2026-11-25 — CF11b/c, лексический seal и остановленный CAS

Остановленный библиотечный режим проверяет идентичность исходной пары,
точную запись `building`, рецепт и набор документов. Сверка читает
Markdown потоком и сопоставляет исходный абсолютный путь и сохранённый
хеш. Локальная SQLite подтверждает ревизию и набор чанков Tantivy.
Проверка ограничивает размеры управляющих файлов Tantivy и значения SQLite.
Seal описывает эпоху, исходный и целевой ID, план, рецепт, схему и размеры
файлов по именам.
Объём учитывает seal, а порядок синхронизации сохраняет данные и имена
до обновления указателя.

`.prepare.lock` охраняет кандидата. Короткая фаза под `.writer.lock`
повторно проверяет выбранный head и его ревизию. Одна транзакция с
`synchronous=EXTRA` связывает проверенный digest, делает новый head
активным и переводит предыдущий в retired. Прерванная запись до commit
оставляет `building` с пригодным либо неполным seal. Повтор принимает
идентичные байты. Ошибка commit возвращается вызывающему коду. Если
остановленный повтор находит оставшийся WAL или hot journal, SQLite
выполняет своё восстановление. Оставшиеся sidecar-файлы, например
неактивный rollback journal, приводят к отказу. Если head уже указывает
на целевую пару, повтор подтверждает её
и синхронизирует реестр и содержащий каталог под нативным эксклюзивным
lease SQLite.
Отклонённую подготовку можно отменить прежней операцией.
Внешняя правка после последней сверки относится к следующему проходу
совместимого писателя. Обычный runtime пока продолжает использовать v4.

## Delta 2026-11-25 — CF13, входная политика локальной установки

`provisioning.models` и `provisioning.runtime` принимаются только из
глобального v2. Поля отражаются в effective view с нативной доступностью
FastEmbed. CLI один раз захватывает политику перед созданием источника.
Её таймеры ограничивают HTTP connect, ожидание ответа и чтение тела.
Размеры включают жёсткие верхние пределы из NFR-3 и рабочие лимиты
внутри них. Диск проверяется по закреплённым размерам с множителем 3/2
и допустимым запасом от 256 MiB. Порог загрузки не меняет проверку хеша.

Установщик модели держит эксклюзивную блокировку на время работы.
При занятой блокировке выдерживает настроенную паузу между попытками
и освобождает дескриптор на каждом исходе. Установка ONNX проверяет
предел перед загрузкой и ограничивает распаковку размером ожидаемой
библиотеки плюс один байт. Политика не меняет pin, fingerprint,
поисковые артефакты или уже загруженную модель.

## Delta 2026-11-25 — CF12, ёмкость очередей и повторы watcher

Глобальный v2 задаёт размеры native и batch очередей при создании
watcher. Нативные callback и forwarder по-прежнему используют
backpressure. Управляемый producer освобождает получателя событий до Drop
нативного владельца. На Linux и Windows notify отправляет запрос
закрытия своему потоку, на macOS ждёт его. Управляемый блокирующий
адаптер паркует producer при полной std-очереди с шагом проверки 10 мс.
Сигнал остановки будит producer через unpark. В публичном адаптере
канал принадлежит вызывающему коду и сохраняет blocking rendezvous.
Нативный watcher публичного адаптера закрывается из guard и может
прервать ожидание отправки события. Глобальные изменения требуют restart.

Повторы разрешаются вместе с общей конфигурацией проекта. Пакет
захватывает их при начале обработки. При повторе фильтры, стадии и
vector source получают свежую ревизию. Счётчики, пауза lease и предел
transient остаются от первоначального пакета, включая его диагностику.
Когда исходный deadline обрывает ожидание, запись в status получает
собственный допуск на служебную работу. Срок индексации сохраняется.
Настройки управляют лишь worker и не меняют рецепты поиска и индекса.

## Delta 2026-11-25 — CF2 I19/I65, настройки SQLite и pool из v2

Глобальные `store` и `read_pool` делегируют проверку DbSpec и ReadPoolSpec.
SQLite durations проверяются до открытия файлов. Активация CLI daemon
берёт оба resolved policy из каждого LaunchSnapshot ровно один раз.
Прямые index, search и sync разрешают тот же снимок, из которого получены
остальные настройки команды. Explicit library policies используются их
собственными entry points. Обычный reload проекта не перестраивает
глобальный pool. Изменение времени или числа соединений применяется
после restart без эффекта на persisted schema, поколения или cache IDs.
Остановленные Shared `status` и `list` валидируют профиль для допуска
и открывают SQLite со своей standalone policy. Ошибки таблиц
`store`/`read_pool` не закрывают этот диагностический путь.

## Delta 2026-11-25 — CF6, файловая политика ресурсов dense

DenseSpec принимает частичные overrides только из глобального v2. CLI daemon
передаёт снимок в создание Shared, а прямой search использует свой глобальный
снимок. Конструкторы с explicit typed policy сохраняют этот вход. Порог ANN
и ограничения памяти проходят через одно существующее правило допуска сборки
и backfill. Срок повтора измеряется от момента ошибки с помощью elapsed,
поэтому сложение большого Duration с Instant не требуется.

AnnStore получает число сохраняемых поколений при создании DenseCache.
Очистка по поколениям сохраняет все рецепты внутри выбранных поколений,
учитывает in-process slot pins и не меняет графы. Общий дисковый бюджет
остаётся best-effort и сохраняет минимум один каталог для рассмотренных
слотов. Смена политики не отменяет имеющиеся аренды и не вводит live shrink.

## Delta 2026-11-25 — CF9 I08, настройки писателя Tantivy

WriterSpec принимает `index.writer` только из глобального v2, рядом с
независимым per-project `index.chunk`. После валидации Rust передаёт три
параметра в `IndexWriterOptions` каждого нового writer. Явные дефолты
совпадают с действующим Tantivy 0.26.2: 20 MB, один worker и четыре merge
threads. Проверка арены повторяет приватную границу pinned dependency.
Изменение применяет новую рабочую политику без изменения identity чанков,
tokenizer version или Tantivy schema.

## Delta 2026-11-26 — CF11c, чтение и sync Website daemon

Допуск Website сверяет существующий проект с каталогом, захватывает
installation epoch, затем открывает writer реестра и подготовленные
readers этой же эпохи. Запросы поиска и метаданных открывают одну локальную
SQLite под project/generation leases. Статусы используют локальные
счётчики и registry sync history. Внутренние chunk IDs относятся к
наблюдаемому поколению. После публикации ссылки на чанки следует получить
заново через поиск.

Явный `sync` передаёт владение принятой фоновой задачей существующему
JobRoot. Подготовка и восстановление своей незавершённой попытки используют
общий с прямым `index` coordinator. Публикация проверяет захваченную ревизию
настроек, пишет head и terminal Done одной SQLite-транзакцией и проверяет
deadline перед её фиксацией. Завершение ошибки записывает Error только для
ещё активной задачи. Readiness читает из реестра ID физического поколения
в отчёте и сверяет его с выбранной локальной парой. Два кратких чтения
разделены проверкой Tantivy, чтобы обнаружить новую задачу Sync во время
этой проверки. При неизменных эффективных настройках повторное
подключение сохраняет ревизию принятой задачи. Если terminal write
не удался, следующий владелец слота завершает оставшуюся запись перед
созданием новой задачи.

## Delta 2026-11-26 — согласование ссылок на чанки

`chunk-ref-v1` объявляется, если daemon обслуживает каталог v5. Клиенты
проверяют capability на конкретном соединении перед отправкой opt-in search
или `read_neighbors_at`. Размер и формат ссылки ограничены протоколом.
Запрос удерживает допуск на дополнительные поля ответа в своём
существующем payload budget. `ask_docs` выбирает связанный с ревизией
инструмент при наличии каталога и обычный `read_neighbors` на v4.
Для запущенного v5 Website MCP получает фиксированный проект через
реестровый read-only вызов, проверяет канонический cwd и использует
`BindReadOnly`. Допуск генеративных задач в v5 относится к Shared daemon.

## Delta 2026-11-27 — Bootstrap dependency ownership and vector inputs

The CLI captures whitelisted bootstrap values, with origin, before daemon
launch. A daemon-owned lazy CPU pool serves HNSW insertion and FastEmbed
tokenization/inference. Sessions acquire their mutex on the caller before
entering Rayon. CLI entrypoints freeze the existing tokenizers parallelism
switch without changing process environment. The embedded constructors keep
their compatibility policy. The process-global ORT library is loaded once,
with its actual path retained under the same lock. A different path is an
admission error requiring restart. Failed native loads are retryable.

ADR amendment for the existing HNSW and FastEmbed dependencies. The already
locked `rayon = 1.12.0` and `tokenizers = 0.23.2` become direct dependencies
for their explicit execution APIs. No package/version is added or changed.
Tokenizers remains optional under `hybrid-local` with defaults disabled.

A v5 generation can carry an optional document-input fingerprint in its seal.
The fingerprint binds traversal and chunk policy but excludes Tantivy
tokenization. Consumers still bind vectors to the embedding recipe and the
hash of each actual input. The planner requests a vector action when the
recipe changes or the old seal cannot prove equality. An index-only reviewed
replacement fails safely on a cache miss, without invoking inference.
Generation preparation, source checks, old reader leases and CAS keep their
existing publication boundary.

## Delta 2026-12-31 — I64. Потоки локального токенизатора

С [DEP6](../dependency-refresh/design.md) FastEmbed продолжает выполнять
вывод в пуле приложения. Внутри вызова tokenizers 1.0 может распределять
кодирование по собственным потокам. В CLI и демоне его предел на вызов
равен `bootstrap.rayon_threads` при включённом параллелизме и 1 при
выключенном. Пул общий для процесса. Настройка на старте не меняет
переменные среды, параметры сессий ONNX или число потоков ANN.

## Delta 2026-12-31 · DEP7

Для CF4c1 на SQLite 3.55.0 допускается единственная регистрация
`docsbase-inspect-v1` без смены VFS по умолчанию. Адаптер сохраняет
read-only pager и возможность эксклюзивной блокировки существующего файла.
Условия CF4c1-2 и CF4c1-5 неизменны.
[Обоснование](cf4c1-safety.md#dep7).
