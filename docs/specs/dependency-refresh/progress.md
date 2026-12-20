# Dependency refresh progress

2026-12-20 · Task DEP1: complete (FR-1–2, local SC-1).
Ruling: targeted updates preserve the crate names and both reviewed path
overrides. The age and checksum audit passed for 488 registry entries.
Ruling: 892 library tests, 62 configuration tests, 13 watcher tests and 86
search benchmark tests passed on Linux. The frozen quality gate, lean
dependency check, offline syscall check, formatting and strict Clippy passed.
Native CI results are recorded on the PR.

2026-12-20 · Task DEP2: complete (FR-3, local SC-2).
Ruling: проверка типов Web прошла без предупреждений. Установка по lock-файлу
и полный аудит прошли без исключений. Прошли 1 тест состояния панели,
7 сценариев Chromium, 71 тест клиента, 15 тестов примера, проверки архива
и встроенных ресурсов, HTTP-пример с демоном и 892 библиотечных теста Rust.
Ruling: первому запуску библиотечных тестов не хватило места для резерва
каталога. Повтор после очистки временной сборки прошёл с прежними лимитами.
Форматирование и строгий Clippy прошли. Результаты CI фиксируются в PR.

2026-12-20 · Task DEP3: complete (FR-4, local SC-3).
Ruling: Rig 0.45 прошёл проверку округления, 0.47.2 без явных настроек
JSON изменил младший бит компоненты вектора. С прежними настройками
результат совпал. Обе функции serde_json остались в `hybrid-remote`.
Ruling: на Linux прошли 892 библиотечных теста, 119 проверок в 11 целевых
наборах и отдельная проверка системных вызовов без сети. Эталоны не менялись.
Проверены 488 записей реестра, патчи Mio и Tokio, минимальный граф,
форматирование и строгий Clippy. Результаты CI фиксируются в PR.
