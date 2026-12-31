# DEP6 · Транзитивные зависимости FastEmbed 8

Сравнение с `470e1b0` от 2026-12-31. В Cargo.lock появились 33 новых имени,
исчезли 16, в том числе `onig` и его нативная обвязка `onig_sys`.
Прямых зависимостей не добавлено.

## Выводы

- Проверены 43 добавленные пары имени и версии по
  [базе RustSec](https://github.com/RustSec/advisory-db/tree/69b1c52952634c8ca0ef7285d14b9d47e40342dd).
  Для новых версий не найдено применимых сообщений об уязвимостях.
  Исправления для `bitvec` и `nanorand` уже включены.
  [RUSTSEC-2025-0057](https://rustsec.org/advisories/RUSTSEC-2025-0057.html)
  сообщает о прекращении поддержки `fxhash`. Его подключает `ptr_hash`.
  Для словарей `tk-encode` выбирает `FastPtrHash<NoHash, u64>`.
  При обновлении `ptr_hash` стоит проверить, сохранилась ли зависимость.
- Из новых имён на целевых платформах `radium` запускает скрипт определения
  атомарных операций, `mem_dbg-derive` выполняется как процедурный макрос.
  У обновлённого `ort-sys` включён `disable-linking`, скачивание бинарных
  файлов отключено. Скрипт `tikv-jemalloc-sys` вне этих сборок.
- `colored` распространяется по MPL-2.0.
  [Исходный код и лицензия 3.1.1](https://docs.rs/crate/colored/3.1.1/source/)
  доступны без изменений. У двух пакетов вне целевых сборок,
  `block-pseudorand` и `chiapos-chacha8`, в манифестах нет URL репозитория.
- `tk-encode` требует ровно `unicode-normalization 0.1.25` (Unicode 17)
  вместо 0.1.26 (Unicode 18). Эту же версию получает RMCP, включая
  минимальную сборку. В SDK она используется для имён и URI навыков MCP.
  Сервер таких навыков не публикует. Лексический токенизатор от неё не зависит.

## Состав

Для Linux x64, Windows x64 MSVC и macOS ARM64 сверены графы
`cargo tree --locked --features cli-full --target <triple> -e normal,build`.
Во всех трёх присутствуют следующие 26 новых имён. Лицензии взяты из
манифестов. Проверка графа не подтверждает исполнение кода на целевой ОС.

| Крейт | Подключает | Лицензия |
|---|---|---|
| `arbitrary-chunks 0.4.1` | rdst | Apache-2.0 OR MIT |
| `bit-set 0.8.0` | fancy-regex | Apache-2.0 OR MIT |
| `bit-vec 0.8.0` | bit-set | Apache-2.0 OR MIT |
| `bitcannon 0.1.0` | tk-convert, tk-encode, tk-serialize | Apache-2.0 |
| `bitvec 1.1.1` | ptr_hash | MIT |
| `bytemuck 1.25.2` | wide | Zlib OR Apache-2.0 OR MIT |
| `colored 3.1.1` | ptr_hash | MPL-2.0 |
| `fancy-regex 0.19.2` | tk-encode | MIT |
| `funty 2.0.0` | bitvec | MIT |
| `fxhash 0.2.1` | ptr_hash | Apache-2.0/MIT |
| `hifijson 0.5.1` | tk-serialize | MIT |
| `mem_dbg 0.4.4` | ptr_hash | Apache-2.0 OR MIT |
| `mem_dbg-derive 0.3.4` | mem_dbg | Apache-2.0 OR MIT |
| `partition 0.1.2` | rdst | MIT OR Apache-2.0 |
| `prefetch-index 0.2.1` | ptr_hash | MIT |
| `ptr_hash 2.1.5` | tk-encode | MIT |
| `radium 0.7.0` | bitvec | MIT |
| `rdst 0.20.14` | ptr_hash | Apache-2.0 OR MIT |
| `tap 1.0.1` | bitvec, wyz | MIT |
| `tk-convert 0.1.0` | tokenizers | Apache-2.0 |
| `tk-encode 0.1.0` | tk-serialize, tokenizers | Apache-2.0 |
| `tk-serialize 0.1.0` | tokenizers | Apache-2.0 |
| `wide 1.8.0` | tk-encode | Zlib OR Apache-2.0 OR MIT |
| `wyz 0.5.1` | bitvec | MIT |
| `xxhash-rust 0.8.21` | ptr_hash | BSL-1.0 |
| `yada 0.7.0` | tk-encode | MIT OR Apache-2.0 |

Оставшиеся семь имён видны с `--target all`. Они приходят из ветвей
`cfg(bench)` или `cfg(tuning)` крейта `rdst`.

| Крейт | Подключает | Лицензия |
|---|---|---|
| `block-pseudorand 0.1.2` | rdst | Apache-2.0 OR MIT |
| `chiapos-chacha8 0.1.0` | block-pseudorand | Apache-2.0 OR MIT |
| `is-terminal 0.4.17` | criterion | MIT |
| `nanorand 0.6.1` | block-pseudorand | Zlib |
| `tikv-jemalloc-sys 0.5.4+5.3.0-patched` | tikv-jemallocator | MIT/Apache-2.0 |
| `tikv-jemallocator 0.5.4` | rdst | MIT/Apache-2.0 |
| `voracious_radix_sort 1.2.2` | rdst | MIT |
