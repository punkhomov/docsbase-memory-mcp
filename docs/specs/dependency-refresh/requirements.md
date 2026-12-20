# Dependency refresh

## 2026-12-20 · DEP1

- FR-1. Update compatible Rust dependencies without changing the manifest,
  toolchain, feature selection, vendored sources or search baseline. Keep
  the existing SQLite and Serde pins for this batch.
- FR-2. Keep the default dependency graph offline and retain the
  [14-day publication policy](../../supply-chain.md).
- SC-1. Check the lock against the registry and the reviewed vendor trees.
  Exercise configuration, file watching, search quality and offline behavior.
  Require formatting, strict Clippy and the four required PR checks.

## Delta 2026-12-20 · DEP2

- FR-3. Обновить сборку Web до Vite 8 и совместимых версий Svelte 5 и
  плагина. Сохранить версии Node, pnpm и TypeScript, правила установки,
  генерацию файлов клиента и примера и работу встроенной панели без Node.
- SC-2. Проверить установку по lock-файлу, полный аудит, форматирование,
  типы, сборки и тесты трёх пакетов. Проверить архив клиента, панель в
  Chromium, встроенные ресурсы CLI и HTTP-пример с настоящим демоном.

## Delta 2026-12-20 · DEP3

- FR-4. Обновить Rig до 0.47.2 только в `hybrid-remote`. Сохранить контракты
  генерации, эмбеддингов и переранжирования, выбор транспорта и поведение
  сборки по умолчанию без сети.
- SC-3. Проверить округление компоненты вектора до `f32` на границе двух
  значений, кодеки и модели без платных запросов, состав графа по умолчанию,
  работу без сети, возраст и контрольные суммы пакетов, локальные патчи
  и обязательные проверки CI.
