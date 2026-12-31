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

## Delta 2026-12-20 · ADR-DEP2. Сборка Web на Vite 8

Обновляем Vite, плагин и проверку типов вместе. В пробной сборке с Vite 6
и плагином 5 новый `svelte-check` не распознал конфигурацию Svelte в 15
компонентах. [Vite 8](https://vite.dev/blog/announcing-vite8) использует
Rolldown. Его платформенные пакеты выбираются по lock-файлу при установке.
Прямых зависимостей не добавляем. Правила проверки возраста пакетов и
запрета скриптов установки сохраняются.

### Dependencies + rationale

| Пакеты | Обоснование |
| --- | --- |
| Vite 8.4.1, vite-plugin-svelte 7.3.3, Svelte 5.60.2, svelte-check 4.7.9 | Совместимая сборка и проверка компонентов. Из графа уходит deepmerge. |
| Tailwind и его плагин 4.3.5, tailwind-merge 3.7.3, @lucide/svelte 1.88.0 | Проверяем стили и значки на обновлённой панели в Chromium. |
| Playwright 1.65.2, Biome 2.6.10, @types/node 24.19.4 | Браузер для тестов панели, единая версия форматтера и его схем, типы текущей ветки Node. |

Только в `web/tsconfig.json` включаем `noEmit`. Файлы панели выпускает Vite,
а проверка типов больше не пытается перезаписать `src/shared/api/latest.js`.
Клиент и пример по-прежнему выпускают файлы через `tsc`.

## Delta 2026-12-20 · ADR-DEP3. Обновление кодеков Rig

### Dependencies + rationale

| Пакет | Обоснование | Подключение |
| --- | --- | --- |
| rig-core и rig-http 0.47.2 | Обновлённые кодеки OpenAI и сокрытие ключа в отладочном выводе запросов | Только `hybrid-remote`, прямым остаётся `rig-core` с `default-features = false` |

В [Rig 0.47](https://github.com/0xPlaygrounds/rig/releases/tag/v0.47.0)
изменились интерфейсы провайдеров. Сохраняем область применения из ADR-RIG1
с последующими дополнениями для Chat Completions. Проверяем кодирование
и декодирование на локальных ответах. Транспортом, повторами и ограничениями
запросов по-прежнему управляет docsbase.

Rig 0.47.2 больше не включает `serde_json/float_roundtrip` и
`serde_json/preserve_order`. Включаем их явно в `hybrid-remote`, сохраняя
разбор чисел и порядок ключей прежней сборки. Иначе при повторном разборе
JSON для эмбеддинга значение ровно посередине между двумя числами `f32`
превращается в `0x3c13a01d` вместо прежнего округления к чётному
`0x3c13a01e`. Проверка проходит через транспорт с локальным ответом и
настоящий кодек. В сборке по умолчанию обе функции остаются выключены.

## Delta 2026-12-20 · ADR-DEP4. Совместимость протокола MCP

С RMCP 3.8.0 процесс `docsbase mcp` закрывает stdout при получении
`notifications/cancelled` до `initialize`. Принимаем исправление
[RMCP 3.12.1](https://github.com/modelcontextprotocol/rust-sdk/releases/tag/rmcp-v3.12.1)
и указываем эту версию как нижнюю границу в Cargo.toml. Сервер пропускает
такое уведомление, пока нет активных запросов. Ограничение
кадра остаётся на стороне `CappedRead` перед `AsyncRwTransport`.

### Dependencies + rationale

| Пакет | Обоснование | Подключение |
| --- | --- | --- |
| rmcp 3.12.1 | Исправление инициализации stdio | Прежние функции сервера и транспорта, без функций по умолчанию |
| jiff, jiff-core и jiff-static 1.1.0 | RMCP использует jiff для времени вместо chrono | В lock-файле остаётся и ветка jiff 0.2 для env_logger |
| unicode-general-category 1.1.0 | Категории символов в именах навыков MCP | Транзитивно через RMCP, Apache-2.0 |
| unicode-normalization 0.1.26 | Нормализация NFKC таких имён и сегментов URI | Транзитивно через RMCP, (MIT OR Apache-2.0) AND Unicode-3.0 |

Обе библиотеки Unicode согласованы как обязательные зависимости модели
`rmcp::model::skill`. Они входят и в минимальную сборку. Нормализация
имён в SDK не меняет токенизацию документов или формат поискового индекса.

Версию запроса определяет RMCP. В [протоколе 2025-06-18](https://modelcontextprotocol.io/specification/2025-06-18/server/tools#structured-content)
и 2025-11-25 в `structuredContent` допустим только объект. Для таких клиентов
массив передаётся один раз в `content[0].text` в виде JSON. Начиная с
[2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/server/tools#structured-content)
массив доступен и в `structuredContent`. Новые клиенты указывают версию
в `params._meta` каждого запроса. Проверяем оба варианта на одном индексе.

У старых клиентов, читавших только `structuredContent`, меняется способ
получения массивов. [Переход](../../MCP.md#reading-tool-results) согласован.
Данные результатов, объектные ответы, IPC и формат ошибок сохраняются.

### Delta 2026-12-20 · Один текстовый блок

Для старого клиента фронтенд формирует только текст, если результат не
объект. Передача массива в двух полях заставляет RMCP повторно разобрать
числа для сравнения. В минимальной сборке при малом значении `score`
округление меняло последнюю цифру и RMCP добавлял второй текстовый блок.
Формируем ответ сразу в допустимом формате, сохраняя разбор чисел и оценки.

## Delta 2026-12-31 · DEP5. Serde и Node.js

Обновляем нижние границы Serde и serde_json в Cargo.toml. Предыдущая
[Serde 1.0.229](https://crates.io/crates/serde/1.0.229) отозвана.
Вместе с Serde обновляются serde_core и serde_derive до 1.0.230.
[serde_json 1.0.157](https://github.com/serde-rs/json/releases/tag/v1.0.157)
проходит проверку возраста. Сохраняем настройки чисел и порядка ключей
из ADR-DEP3 и проверяем оба формата ответа из ADR-DEP4.

[Node.js 24.24.0](https://nodejs.org/en/blog/release/v24.24.0) заменяет
прежнюю версию сборки из спецификаций local-web и website-search.
CI и релиз читают общую версию из `.node-version`. Публичный клиент
сохраняет нижнюю границу движка, поскольку его API и код не меняются.

## Delta 2026-12-31 · DEP6. Локальные модели

Обновляем версии из ADR-17. В [FastEmbed 8.0.0](https://docs.rs/crate/fastembed/8.0.0/features)
включаем `onnx` и `fancy-regex`. Вторая функция нужна для `Replace`
в multilingual-e5-small. Одной проверки BGE и Jina недостаточно, они
загружаются и без неё. Автоматическая загрузка среды и моделей отключена.

[ort rc.15](https://docs.rs/ort/2.0.0-rc.15/ort/environment/index.html)
получает `load-dynamic` напрямую. Первым вызовом остаётся `init_from`
с проверкой фактического пути библиотеки. Затем FastEmbed создаёт
и удерживает единственную среду API 24 для обеих стадий. Повторное создание
среды запрещено даже после освобождения первой. Ограничение для встраивания
описано в [CONFIG.md](../../CONFIG.md#rules).

[tokenizers 1.0](https://docs.rs/tokenizers/1.0.0/tokenizers/parallelism/index.html)
выделяет собственные потоки для крупных пакетов. На старте передаём ему
лимит Rayon с учётом вызывающего потока, при отключении параллелизма
передаём 1. Рецепт локальной модели, лексический индекс и эталон поиска
сохраняются. [Разбор транзитивных изменений](dep6-transitives.md).

## Delta 2026-12-31 · DEP6a. Linux и ONNX Runtime

В Debian x86_64 с glibc 2.41 статические сборки до и после DEP6 падают
в одной инструкции ONNX Runtime 1.24.4 при обращении к локальным данным
потока. В отдельном опыте программа на C загружает библиотеку через
`dlopen` и вызывает `CreateEnv`. Со статической glibc процесс падает,
с динамической создаёт среду и сессию BGE. Проверки состава CLI, размера
и статической линковки не создают сессию модели.

До отдельного решения о формате поставки рекомендуем для FastEmbed
[установку через Cargo](../../INSTALL.md#linux-and-fastembed). Проверка
пути исполняемого файла важна и для демона, поскольку `docsbase install`
регистрирует запущенный бинарник.

## Delta 2026-12-31 · DEP7

SQLite до 3.54 может вернуть неинициализированную память, если локальный
пользователь открыл подменённую пару БД и WAL с разными размерами страниц.
Обновляем rusqlite 0.40.2 → 0.44.0 и libsqlite3-sys 0.38.2 → 0.41.0 с
[SQLite 3.55.0](https://sqlite.org/releaselog/3_55_0.html). В Cargo.lock
также обновляются sqlite-wasm-rs и rsqlite-vfs для WebAssembly. В нативных
сборках их нет. Новых имён пакетов и изменений схемы нет.

Для инспекции нужен неизменяемый pager и эксклюзивная блокировка на одном
файле. Начиная с SQLite 3.54 для immutable-файла pager снимает READWRITE
перед вызовом xOpen. Вводим отдельный VFS с одной заменой xOpen и отключённым
удалением. [Обоснование и ограничения](../component-configuration/cf4c1-safety.md#dep7).

## Delta 2026-12-31 · DEP8

В [Tantivy 0.27.0](https://github.com/quickwit-oss/tantivy/blob/67889269cae67063c372bc236b102d632a021568/CHANGELOG.md)
исправлены ошибки разбора запросов и чтения позиций. Вместо rust-stemmers
используется frostem. Для `adding` английский стем меняется с `ad` на `add`.
Новая версия токенизатора входит и в файл версии, и в рецепт индекса.
При переходе с 7 на 8 поиск отказывает до [переиндексации](../../INSTALL.md#upgrading-the-index).
Формат SQLite и эталонные ответы сохраняются.

После удаления SegmentComponent::iterator берём сегменты через load_metas.
Проверяем postings, позиции, быстрые поля, нормы полей, словарь и хранилище
документов, а при наличии удалений ещё и их битовую карту. Временное
хранилище не входит в опубликованный индекс. Список кандидатов Tantivy
включает необязательные файлы, а validate_checksum на уровне Index учитывает
только файлы из .managed.json. Поэтому проверяем каждый обязательный путь
отдельно, сохраняя обратный вызов перед чтением. Для пользовательских
расширений набора проверяемых файлов нет. Проверка запрещает повторное
использование поколения, и индексатор переходит к обычной пересборке.

### Транзитивные изменения DEP8

Все три новых имени пришли через Tantivy в нативные графы Linux, Windows
и macOS. У них нет скриптов сборки. Среди 19 новых пар имени и версии
аудит RustSec не выявил новых уязвимостей. Переход lru с 0.16.4 на 0.18.5
снимает предупреждение о некорректном использовании памяти. У tantivy-columnar
появляется параллельная ветвь rand 0.9, у tantivy-sstable — zstd 0.14.

| Пакет | Назначение | Лицензия |
|---|---|---|
| frostem 1.20260821.8 | Стеммеры Snowball | BSD-3-Clause |
| serde-tuple-vec-map 1.0.1 | Сериализация промежуточных агрегаций | MIT |
| unwrap-infallible 1.0.0 | Извлечение результата без возможной ошибки при отображении ID документов | MIT OR Apache-2.0 |

## Delta 2026-12-31 · DEP9

[zip 9.9.0](https://docs.rs/crate/zip/9.9.0) опубликован 2026-11-28.
На 2026-12-31 версии 9.10.0 и 9.10.1 ещё не прошли 14-дневную выдержку.
Восемь уведомлений RustSec для zip 8.6.0 касались в том числе массовой
распаковки, символьных ссылок, потокового чтения и дополнительных кодеков.
Как и прежде, у нас проверяются размер и SHA-256 загрузки, читается одна
запись через by_index с ограничением длины, а путь назначения берётся
из встроенной таблицы. В 9.x метод name возвращает Result. При ошибке
возвращаем Admission до создания выходного файла.

Оба архива ONNX Runtime 1.24.4 для Windows x64 и ARM64 содержат записи
типов Stored и Deflate. Для DLL используется Deflate. Оставляем только
deflate-flate2 с уже включённым бэкендом Rust в flate2. При смене архивов
нужно сверять и методы сжатия записей. Загрузка архивов остаётся явной,
реальные архивы проверены отдельно от автономных тестов.

### Транзитивные изменения DEP9

По сравнению с DEP8 исчезли 15 имён пакетов и вторые версии
constant_time_eq, zstd и zstd-safe. Обновлён typed-path с 0.12.4 до 0.13.0
(MIT OR Apache-2.0). Единственное новое имя — zeroize_derive 1.5.0
(Apache-2.0 OR MIT), процедурный макрос из
[RustCrypto/utils](https://github.com/RustCrypto/utils). Его подключает
zeroize через zip. Он выполняется при компиляции на хосте, скрипта
сборки нет. В графах cli-full для всех трёх платформ присутствует.
