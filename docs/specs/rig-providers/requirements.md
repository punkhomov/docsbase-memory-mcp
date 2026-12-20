# Rig providers — первый этап

Дата: 2026-11-12. Tracking: #128.

## Цель и границы

Внедрить Rig в существующий OpenRouter embeddings/rerank путь и эмпирически
проверить совместимость. Это законченный первый этап миграции провайдеров;
генерация, новые провайдеры, ask_docs и async orchestration остаются в #128/#81.

- FR-1: единственный runtime путь OpenRouter использует кодеки Rig; без нового
  пользовательского режима, флага или параллельного реестра.
- FR-2: сохранить model/cache identity, query/document роли, dimensions,
  batching, normalization, top_n, сортировку и атрибуционные заголовки.
- FR-3: до записи в cache проверить количество, размерности, диапазон и
  уникальность индексов. Ответ без индексов означает порядок входа; смешанный
  ответ запрещён. Нечисловые/непредставимые f32 значения запрещены.
- FR-4: сохранить transport seam, timeout, retry/status mapping, blocking guard
  и отсутствие скрытого fallback. Не создавать новый runtime/retry слой.
- FR-5: FastEmbed остаётся в том же Provider/Stages механизме с прежним
  provisioning и cache. Не подключать второй FastEmbed/ORT.
- FR-6: Cargo default и hybrid-local не включают Rig или remote HTTP stack.
  Новые зависимости проходят 14-дневный cooldown, MSRV согласован с CI.
- FR-7: задокументировать проверенные несовместимости, ограничения этапа и
  следующие шаги; не объявлять поддержку непроверенных remote моделей.

## Приёмка

- SC-1: fixture/contract tests проверяют FR-1–FR-4, включая переставленные
  индексы, отсутствие usage, неверные индексы/размерности и finite f32.
- SC-2: default dependency tree не содержит Rig/reqwest; проверены local и
  cli-full сборки, golden search без изменения baseline.
- SC-3: fmt, clippy, функциональные проверки и независимый review; native CI
  проверяется отдельно от локального Linux результата. Live вызовы не обязательны.

## Delta 2026-12-19 · RIG2 · #128

- FR-8. Resolve generation through the existing model address, global provider
  records, registry and daemon execution owner. Preserve FastEmbed and OpenRouter
  retrieval, existing OpenRouter chat addresses and offline compilation.
- FR-9. Add Inception and named compatible Chat Completions profiles. Refuse
  unsupported tasks, undeclared profile models and disabled providers. Never
  accept destinations or credentials from projects or tool arguments. Provide
  machine readiness and a configuration projection without URLs or credentials.
- FR-10. Bound ordinary SSE replies by ASK1 limits before dispatch. Keep
  reasoning private, preserve tool IDs and usage, reject incomplete streams.
  Retain one attempt per turn and the shared deadline and cancellation.
- FR-11. Reflect initial dense availability and per-search stages in the
  harness, align schemas with read limits and skip empty evidence.
- SC-4. Deterministic provider, daemon, CLI, configuration and offline tests,
  strict Clippy and required native CI. Live availability and gains from prompt
  changes require separate measurements.

## Delta 2026-12-20 · RIG3

- FR-12. The OpenRouter rerank probe sends two distinct synthetic documents
  and requests both scores in one attempt. Reject missing or duplicate
  indices before accepting the model.
- FR-13. Add an ignored `ask_docs` test for Inception Mercury 3 that requires
  explicit billing opt-in. Keep the OpenRouter test free-only. Both use a
  temporary guide, allow at most four turns and require a cited answer.
- SC-5. Cover the probe offline, document manual commands and distinguish
  observed generation results from separate retrieval failures.

## Delta 2026-12-20 · RIG4

- FR-14. For OpenRouter CLI key, embed and rerank probes, identify the
  operation and give actionable hints for HTTP and transport failures.
  Preserve the HTTP status when available. Distinguish access, credit,
  rate, request, model and service failures. Keep keys, raw responses and
  transport details out of these errors. Reject malformed keys before sending.
  Preserve single attempts and stop before configuration writes on failure.
- SC-6. Exercise the failure classes offline, including generic and degraded
  HTTP 400 replies, a large body, redaction, request counts and a CLI refusal
  without a write. Document the difference between key and model checks.
