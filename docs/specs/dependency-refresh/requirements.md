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

## Delta 2026-12-20 · DEP4

- FR-5. Обновить RMCP до 3.12.1. При отмене до `initialize` клиент должен
  иметь возможность завершить инициализацию и выполнить запрос по тому же
  stdio-соединению. Сохранить ограничение размера кадра.
- FR-6. Передавать массивы и объекты согласно версии протокола MCP. Сохранить
  данные результатов, объяснение поиска и коды ошибок. Описать переход для
  клиентов, которые читают только `structuredContent`.
- SC-4. На реальном процессе проверить отмену до инициализации. Для версий
  2025-06-18, 2025-11-25 и 2026-07-28 проверить поиск с непустой, пустой
  и расширенной выдачей. Проверить IPC, ограничения, работу без сети,
  состав зависимостей и обязательный CI.

### Delta 2026-12-20 · Уточнение SC-4

Проверить, что успешная выдача с малым `score` содержит ровно один блок
текста в минимальной и полной сборках.
