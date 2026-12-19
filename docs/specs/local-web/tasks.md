# Задачи

- W1: аудит, ADR, новые безопасные IPC-контракты и настройки.
- W2: HTTP/сессии/пул/отмена/запуск/встроенные ресурсы, integration tests.
- W3: Svelte UI, типы/runtime validation, реальные Playwright сценарии.
- W4: CI/release/документация, отмена size cap, полная проверка и review.

- W5: pnpm/Node pins, strict supply-chain policy, Biome and native build migration.
- W6: Lucide + shadcn-svelte primitives, preserved UI, licensed embedded assets.

## Delta 2026-11-13 — W7 (#138)

- [x] Воспроизвести незащищённый announcement interval в свежем subprocess (RED).
- [x] Зарегистрировать OS shutdown receiver до URL/browser; SIGINT/SIGTERM GREEN.
- [x] Сохранить real-daemon lifecycle test, добавить фактический exit status.
- [x] Полный cli-full suite, full/lean Clippy/fmt, fresh task review.
- [ ] Fresh combined final review, обязательный native CI и аудит inventory.
  Доставка вместе с CF6b в PR #137.

## Delta 2026-12-19 — W8. Vite в PR #223

Обновить существующий Vite до 6.4.6 для устранения GHSA-p4f5-76q4-ffq7.
Проверить аудит, установку по lock-файлу, сборку и браузерные тесты.
Политику возраста пакетов, доверия и выполнения скриптов сохранить.
