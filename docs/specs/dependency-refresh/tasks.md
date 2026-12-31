# Dependency refresh tasks

## 2026-12-20 · DEP1

New crates: none.

- [x] Update the compatible Cargo lock entries and review dependency changes (FR-1).
- [x] Verify the default graph, supply chain and focused tests locally (FR-2, SC-1).

## Delta 2026-12-20 · DEP2

New crates: none.

- [x] Обновить инструменты Web и общие версии Biome и типов Node (FR-3).
- [x] Проверить поставку, три пакета, браузер и интеграцию с CLI (SC-2).

## Delta 2026-12-20 · DEP3

New crates: none.

- [x] Обновить Rig и сохранить настройки разбора JSON удалённых провайдеров (FR-4).
- [x] Проверить кодеки, округление и изоляцию сетевого слоя (SC-3).

## Delta 2026-12-20 · DEP4

New crates: `unicode-general-category` и `unicode-normalization` для
проверки категорий символов и нормализации имён в RMCP (ADR-DEP4).

- [x] Обновить RMCP и проверить обработку уведомления до инициализации (FR-5).
- [x] Проверить результаты трёх версий протокола и описать переход (FR-6, SC-4).

## Delta 2026-12-31 · DEP5

New crates: none.

- [x] Обновить Serde и serde_json без побочных изменений графа (FR-7).
- [x] Обновить Node.js в рабочем пространстве и сохранить совместимость SDK (FR-8).
- [x] Проверить поставку, сборки, тесты и протоколы (SC-5).

## Delta 2026-12-31 · DEP6

New crates: прямых нет. [Транзитивные зависимости](dep6-transitives.md)
рассмотрены вместе с изменением Cargo.lock.

- [x] Обновить FastEmbed до 8.0.0, tokenizers до 1.0.0, ort до 2.0.0-rc.15 (FR-9).
- [x] Ограничить параллелизм токенизатора и проверить настройку (FR-10).
- [x] Сверить модели и проверить зависимости, автономную сборку и поиск (SC-6).

## Delta 2026-12-31 · DEP6a

New crates: none.

- [x] Описать ограничение и установку через Cargo в README и INSTALL (FR-11).
- [x] Сравнить статические сборки и проверить динамические CLI и демон (SC-7).

## Delta 2026-12-31 · DEP7

New crates: none.

- [x] Обновить rusqlite и bundled SQLite, проверить четыре версии в lock-файле (FR-12).
- [x] Сохранить эксклюзивную блокировку и запрет записи в инспекторе (FR-13).
- [x] Проверить ошибки открытия, блокировки, сохранность БД, поиск и сборки (SC-8).
