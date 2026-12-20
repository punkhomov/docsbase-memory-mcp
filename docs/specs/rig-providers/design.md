# Design и ADR-RIG1 — кодеки Rig, транспорт docsbase

## Решение, 2026-11-12

Принято для первого этапа #128. Используем rig-core =0.45.0, default-features=false,
только в hybrid-remote. Дата публикации 2026-10-19T17:49:32Z из crates.io sparse
index; 0.46.0 опубликован 2026-10-31 и ещё не прошёл 14 дней. MSRV 1.97.1
(объявлен самим Rig), обновляется во всех CI workflows. Nightly остаётся
resolver toolchain для cooldown; Rust 1.100.0 manifest 2026-11-12 ещё даёт 404.

### Dependencies + rationale

| Crate | Назначение | Features |
|---|---|---|
| rig-core =0.45.0 | OpenAI-compatible embedding/rerank Wire encode/decode | default-features=false, optional hybrid-remote |

Rig 0.45 разделяет чистый Wire и async driver/transport. Используем Wire::encode
и wire::decode_reply поверх существующего синхронного Transport. Это реальный
рабочий путь, не fallback или opt-in эксперимент. ReqwestTransport, retries,
лимиты batch и наши Embedder/Reranker контракты остаются владельцами исполнения.
Rig не получает собственный reqwest, agent runtime или vector store.

## Границы и совместимость

| Контракт docsbase | Решение |
|---|---|
| Provider registry, config/readiness | Прежняя единственная фабрика |
| OpenRouter payload/response | Кодеки Rig и небольшие compatibility поправки |
| query/document | Явно добавляем input_type: search_query/search_document |
| embedding index | Проверяем и упорядочиваем raw data до Rig decode |
| f64 в Rig / f32 в cache | Проверяем representability, затем конвертируем |
| normalization/cache key | Сохраняем прежний f32 L2 и identity |
| rerank | Включаем /rerank в локальной копии dialect, сохраняем top_n |
| credentials/headers | Прежний secret owner; без logging payload/ключа |
| retries/deadline | Только прежний transport, ограничения #81 не решены |
| FastEmbed | Прежний локальный адаптер через общий Provider/Stages |

## Проверенные подводные камни

1. OPENROUTER dialect 0.45 наследует unsupported rerank: нельзя просто вызвать
   стандартный client.rerank. Меняем path в копии dialect на уже используемый
   /rerank, не форкаем SDK.
2. EmbeddingsDecoder игнорирует data.index и сохраняет порядок ответа. Без
   проверки до decode перестановка ответа загрязнит cache чужими векторами.
   Missing index у Rig становится 0; distinction missing/present проверяем раньше.
3. Embedding request не имеет query/document input_type; добавляем его в
   сформированный JSON. Это семантика модели, не необязательная оптимизация.
4. Rig хранит числа в f64, docsbase — f32. Нельзя допускать infinity после cast.
5. rig-fastembed 0.45 зависит от fastembed ^4.5, здесь =7.1.1 и ORT rc.13 с
   собственным load-dynamic provisioning. Его прямое подключение не заменяет
   адаптер и может конфликтовать по native links; не добавляем/не понижаем.
6. Синхронные traits и текущие retries могут долго занимать blocking worker.
   Кодеки позволяют начать миграцию, но не заменяют async/budgets работу #81.

7. Записанные rerank fixtures содержат document: {text: ...}, а Rig ожидает
   Option<String>. Это поле не входит в результат docsbase; удаляем echoed
   document/text перед decode, сохраняя index/score как единственный источник.
8. Cargo feature unification включает serde_json/preserve_order и float_roundtrip
   во всей remote сборке. Golden citations сортируют только ключи JSON objects,
   сохраняя порядок массивов и прежние snapshots. Все четыре упавших snapshot
   были равны прежним после JSON parsing; ranking/content не менялись.

## Альтернативы

- Полностью заменить client на Rig async driver сейчас: объединяет смену
  SDK с execution refactor и рискует вложенными runtimes/retries. Отложено #81.
- Отдельный режим rig-* рядом с openrouter: дублирует конфиг и миграцию. Отклонено.
- Заменить весь retrieval на Rig RAG: вне задачи, наши индексы/cache сохраняются.

## Границы первого этапа

Connect/model probes остаются прежними single-shot проверками: они не являются
вторым runtime режимом и не заменены на Rig verify, чтобы не менять admission
и платность запросов. Metadata usage/model/object и echoed documents раньше
игнорировались; проекция перед decode сохраняет это поведение. Usage для
будущего harness потребует отдельного явного контракта.

Новый Clippy 1.97 требует механической миграции Duration constructors,
let-chains, map_or и test assertions. Эти изменения сохраняют поведение,
проверяются общим suite и не ослабляют lint policy.

## Следующее

После этого этапа: общий async model execution, capability-aware provider
profiles, генерация и custom Inception Chat Completions; bounded ask_docs.
Rig::Local может стать адаптером для нашего FastEmbed, если появится потребитель
его async интерфейса. Обёртка только ради унификации типов сейчас не нужна.

Источники: опубликованные исходники rig-core 0.45.0 (wire.rs, providers/openai/
wire/{dialects,modality}.rs), sparse index rig-core и rig-fastembed;
https://github.com/0xPlaygrounds/rig, https://rig.rs/docs/.


## Delta 2026-11-24 — execution delivered separately

The earlier "next execution" paragraph is historical. #81 is closed following
merged #162 (8b96c8c): async remote execution, budgets and explicit command owners
are documented in [async-remote-orchestration](../async-remote-orchestration/design.md).
RIG1 remains the codec integration from #130. Generation, provider profiles/custom
endpoints including Inception and bounded ask_docs are still future #128 work.
The three additional legacy manual live entries are audited separately in
[maintenance-audit](../maintenance-audit/runtime-callers.md); no live provider
coverage or new provider support follows from their runtime fix.

## Delta 2026-11-24 — ASK1 vertical generation MVP

The ask_docs change adds Rig Completion::prepare, Chat Completions Wire and reply
reassembly to the existing OpenRouter client. The same provider registry gains a
generation capability; FastEmbed keeps its embedding/rerank adapter and explicitly
rejects generation. Model address is required per request in the MVP. Existing
async admission/deadline/cancellation owners execute the bounded read loop; no
second runtime or retry owner is added. Generation sends are single-shot.

Details and validation limitations: [ask-docs](../ask-docs/design.md). This does
not finish #128's persistent generation profiles, custom endpoints/Inception,
streaming, or live compatibility verification for other providers/models.

## Delta 2026-12-19 · ADR-RIG2

RIG1, the #81 execution owner and ASK1 (#170) already provide the retrieval,
admission and bounded tool loop. Keep the same Rig 0.45 wire codec and
replace the OpenRouter-only generation adapter with a single chat generator.
Use [OpenAIConfig.chat](https://docs.rs/rig-core/0.45.0/rig_core/providers/openai/wire/struct.OpenAIConfig.html#method.chat)
explicitly. [Inception Chat Completions](https://docs.inceptionlabs.ai/api-reference/chat/create-a-chat-completion)
and the [streaming guide](https://docs.inceptionlabs.ai/capabilities/streaming)
describe incremental deltas. Diffusion mode would require replacing earlier
text, so it stays off. The transport already bounds and assembles the response.
Split SSE events inside the admitted CPU phase and let Rig assemble calls,
continuation data and usage. MCP still returns a single answer.

The existing provider registry owns two additional generation-only entries.
The first slash still selects a provider. For compatible addresses the next
segment selects a global endpoint and a dedicated environment variable.
The remaining model ID must match the operator's tool list exactly. Built-in
Mercury uses a closed list. Existing OpenRouter addresses remain explicit
caller assertions of tool support, excluding built-in retrieval pins. Redirects
are disabled. Local readiness checks observe credentials without inference.
No new crates, settings registry, runtime, retries, retrieval input or cache
identity changes. See [operator configuration](../../MCP.md#prepared-answers-with-ask_docs).

Search guidance uses the initial project runtime, then reports stages and
degradations from each actual search across reloads. ANN exact fallback still
performs dense search. A failed remote stage remains an error. Scripted
comparisons verify the same source and read count, without estimating model
behavior on a real provider.

## Delta 2026-12-20 · RIG3

Use the search codec to prepare and decode the OpenRouter rerank probe.
Derive `top_n` and the expected result count from the same document array.
Keep the direct transport call and probe status handling to avoid retries.

The two [manual tests](../../MCP.md#live-checks-for-ask_docs) share the
daemon fixture and check the model, answer and host source. The Inception
test requires `DOCSBASE_INCEPTION_SMOKE_MODEL=mercury-3` before creating the
fixture. Each test selects its own provider.

## Delta 2026-12-20 · RIG4

The three OpenRouter probes share credential validation and a status
classifier in the OpenRouter adapter. Map transport failures and non-200
replies to admission errors with fixed text. Use the
[OpenRouter error guide](https://openrouter.ai/docs/api_reference/errors-and-debugging)
for status meanings. A 404 on the key endpoint needs different advice from
a 404 on a model request.

Only inspect HTTP 400 bodies on model probes, up to 64 KiB. Look for
`error.code` equal to `model_not_found` or the
[observed outage](../../MCP.md#live-checks-for-ask_docs) text
`DEGRADED function cannot be invoked` in `error.message` or
`error.metadata.raw`. Fall back to the generic request hint on malformed,
larger or unrecognized replies. Keep success decoding, search retries,
generation and local readiness checks unchanged.

The probe transport preserves non-200 status even if the body cannot be
read. Skip the body except on HTTP 400, where the smaller of the transport
limit and 64 KiB applies. A truncated or invalid UTF-8 error body still
produces a status hint. Success replies and ordinary requests keep strict
body handling.

## Delta 2026-12-20 · Версия кодеков Rig

[ADR-DEP3](../dependency-refresh/design.md) обновляет `rig-core` в ADR-RIG1
до `=0.47.2`. Граница `hybrid-remote`, использование кодеков и управление
запросами со стороны docsbase сохраняются.
