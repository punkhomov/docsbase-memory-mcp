# Tasks

## RIG1 — первый рабочий путь Rig
New crates: rig-core =0.45.0 (ADR-RIG1).

- [x] Проверить версии, границы и записать ADR/requirements.
- [x] Заменить OpenRouter codecs, сохранив transport и контракты.
- [x] Добавить regression tests на обнаруженные несовместимости.
- [x] Проверить cooldown/feature boundaries, test/fmt/clippy.
- [x] Независимый review и исправления, PR и native CI.

Completion contract: FR-1–FR-7 / SC-1–SC-3; подробные результаты в progress.md.
Большой план #128 остаётся открыт; этот этап не реализует harness/new providers.

## Delta 2026-12-19 · RIG2 · #128

- [x] Resolve global generation profiles and task admission (FR-8–9).
- [x] Share the bounded Rig generator and test SSE tools and usage (FR-10).
- [x] Expose stage guidance, accurate tool limits and valid evidence (FR-11).
- [x] Document route selection, migration and support levels.
- [ ] Native acceptance on the reviewed PR (SC-4).

## Delta 2026-12-20 · RIG3

- [x] Fix the single-shot rerank probe and cover incomplete replies (FR-12).
- [x] Add the opt-in Inception test and document live results (FR-13, SC-5).

## Delta 2026-12-20 · RIG4

- [x] Share credential checks and classify OpenRouter CLI probe failures (FR-14).
- [x] Test redaction, single attempts and refusal before writes, and document recovery (SC-6).
