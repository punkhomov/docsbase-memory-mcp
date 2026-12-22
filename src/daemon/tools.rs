//! Tool implementations shared by the daemon and the direct CLI mode so both
//! return identical payloads (FR-20…FR-26, FR-30).

use std::path::{Component, Path};

use serde_json::{Value, json};

use crate::config::Config;
use crate::daemon::session::Stats;
use crate::daemon::{lifecycle, registry};
use crate::error::{Error, Result};
use crate::hybrid::HybridStages;
use crate::hybrid::Ranking;
use crate::hybrid::ann::AnnSearch;
use crate::hybrid::blocking;
#[cfg(test)]
use crate::hybrid::config::DEFAULT_RERANK_WINDOW;
use crate::hybrid::dense::{self, BoundDenseRequest, DenseCache, DenseRows};
use crate::hybrid::dense_metadata::DenseMetadata;
use crate::hybrid::jobs::{self as hybrid_jobs, Coverage};
use crate::hybrid::meta::{
    self, AnnState, Degraded, FiltersMeta, ScoreScale, SearchMeta, Stage, TrimmedMeta,
};
use crate::hybrid::rrf::{RrfSettings, rrf_merge_with_settings};
use crate::hybrid::work::Cancellation;
use crate::index::job::{JobStats, run_full};
use crate::index::tantivy_index::{MAX_HITS, ReadIndex, chunk_id, chunk_id_parts};
use crate::index::{LexicalSettings, QueryMode, lexical_settings};
use crate::ipc::protocol::{PROTOCOL_VERSION, build_id};
use crate::search::RetrievalSettings;
use crate::search::budget::PayloadBudget;
use crate::search::chunk_ref::{self, ChunkBinding};
use crate::search::metadata::{MetadataSource, ProjectReader};
use crate::search::operation::SearchOperation;
use crate::search::payload::{OwnedPayload, PayloadRequest};
use crate::search::retrieval::{self, Dedupe};
use crate::search::scope::{DocumentScope, ScopeRequest, has_tags};
use crate::store::migrations;
use crate::store::models::{Project, ProjectStatus, SyncJob, SyncState};
use crate::store::project_index::{ProjectIndex, with_catalog_pair};
use crate::store::{Db, repo};

#[path = "search_refill.rs"]
mod search_refill;
use search_refill::Refill;

#[cfg(test)]
#[path = "search_payload_tests.rs"]
mod search_payload_tests;

/// `search_docs`: top-k chunks with citation (FR-20).
///
/// # Errors
/// Returns [`Error::Query`] for invalid queries and [`Error::Project`] when
/// the project is not indexed.
pub fn search_docs(db: &Db, cache: &Path, project: &Project, args: &Value) -> Result<Value> {
    search_docs_with(
        &HybridStages::default(),
        &DenseCache::new(),
        db,
        cache,
        project,
        args,
        retrieval::DEFAULT_RRF_CANDIDATE_WINDOW,
    )
}

/// Applies the rerank stage to `ordered` in place (FR-11): the provider
/// receives exactly the candidate window and ranks all of it (`top_n` =
/// `documents.len()`); candidates it did not rank keep their order after
/// the ranked ones.
fn apply_rerank(
    stages: &HybridStages,
    payload: &OwnedPayload,
    query: &str,
    ordered: &mut Vec<(u64, f32)>,
) -> Result<()> {
    if ordered.is_empty() {
        return Ok(());
    }
    let Some(reranker) = stages.reranker.as_deref() else {
        return Ok(());
    };
    let documents = payload.rerank_documents()?;
    // `documents` is bounded by the ordinary or explicitly refilled window:
    // the provider ranks exactly the
    // candidates it received (FR-11); every ranked score is a
    // `relevance_score`, so the tail can never mix score scales.
    let ranked = blocking::enter(|| reranker.rerank(query, documents, documents.len()))?;
    reorder_rerank(ordered, ranked);
    Ok(())
}

fn reorder_rerank(ordered: &mut Vec<(u64, f32)>, ranked: Vec<(usize, f32)>) {
    let mut reordered: Vec<(u64, f32)> = Vec::with_capacity(ordered.len());
    let mut ranked_flags = vec![false; ordered.len()];
    for (index, score) in ranked {
        if let Some(entry) = ordered.get(index)
            && !ranked_flags[index]
        {
            ranked_flags[index] = true;
            reordered.push((entry.0, score));
        }
    }
    // Defensive: candidates the provider did not rank keep the incoming
    // order after the ranked ones (the provider clamps top_n to the
    // candidate count, so this is unreachable with a conforming response).
    for (index, entry) in ordered.iter().enumerate() {
        if !ranked_flags[index] {
            reordered.push(*entry);
        }
    }
    *ordered = reordered;
}

/// Dense candidate list for the RRF stage (FR-15): the query embedding plus
/// cached per-chunk vectors. `Ready` scans the in-memory rows; `TooLarge`
/// streams the cache with a bounded heap, so memory stays flat above the cap.
#[derive(Clone, Copy)]
struct DenseQuery<'a> {
    text: &'a str,
    index: ProjectIndex,
    fetch: usize,
    vector: Option<&'a [f32]>,
}

fn dense_candidates<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    admit: &impl Fn() -> Result<Guard>,
    query: DenseQuery<'_>,
    degraded: &mut Vec<Degraded>,
) -> Result<Vec<(u64, f32)>> {
    let SearchContext {
        stages,
        dense,
        project,
        operation,
        ..
    } = context;
    let Some(embedder) = stages.embedder.as_deref() else {
        return Ok(Vec::new());
    };
    // Search embeds through `embed_query` so local providers apply their
    // registry query prefix (FR-10, SC-9); backfill uses `embed`.
    // A repeated (model, query) pair is served from the query cache: the vector
    // is a pure function of both, so this cannot change the answer
    // (`search-cost` FR-1/FR-3).
    let model_id = embedder.model_id();
    let record = |state, reason| {
        let _revision = if query.index.catalog_generation().is_some() {
            let Ok(guard) = admit() else {
                return;
            };
            Some(guard)
        } else {
            None
        };
        dense.record_bound_outcome(query.index, model_id, state, reason);
    };
    let fresh;
    let vector = if let Some(vector) = query.vector {
        vector
    } else {
        fresh = dense.query_embedding(embedder, query.text, operation.cancellation())?;
        &fresh
    };
    operation.check()?;
    let stream =
        |hashes| stream_hashes(context, query.index, model_id, hashes, vector, query.fetch);
    if context
        .ann_search
        .is_some_and(|settings| !settings.admits_fetch(query.fetch))
    {
        let metadata = in_read_phase(context, source, admit, |reader, index| {
            require_search_index(index, Some(query.index))?;
            DenseMetadata::capture_bound(context.cache, reader.connection(), index)
        })?;
        operation.check()?;
        degrade(degraded, Degraded::ExactFallback);
        record(
            AnnState::Fallback,
            Some("ANN window exceeds the configured ef_max"),
        );
        return stream(metadata.chunks());
    }
    let rows = dense.get_bound_with_metadata_admitted(
        BoundDenseRequest {
            cache_root: context.cache,
            index: query.index,
            model_id,
        },
        operation.cancellation(),
        || capture_dense(source, project, query.index),
        admit,
    )?;
    operation.check()?;
    let fetch = query.fetch;
    match rows {
        DenseRows::Ready(index) => {
            record(AnnState::Ready, None);
            dense::top_k(vector, index.rows(), fetch)
        }
        DenseRows::Ann(ann) => search_graph(
            context,
            source,
            query,
            (model_id, vector),
            &ann,
            degraded,
            record,
        ),
        DenseRows::TooLarge(hashes) => {
            // Above the resident cap by design: exact streaming is the answer,
            // not an error.
            degrade(degraded, Degraded::ExactFallback);
            record(AnnState::TooLarge, Some("above the resident cap"));
            stream(&hashes)
        }
        DenseRows::Building(building) => {
            degrade(degraded, Degraded::AnnBuilding);
            record(AnnState::Building, Some("background build in flight"));
            stream(&building.hashes)
        }
        DenseRows::Failed(failed) => {
            degrade(degraded, Degraded::AnnError);
            record(AnnState::Fallback, Some("the last build failed"));
            stream(&failed.hashes)
        }
    }
}

fn search_graph(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    query: DenseQuery<'_>,
    (model_id, vector): (&str, &[f32]),
    ann: &crate::hybrid::ann::AnnIndex,
    degraded: &mut Vec<Degraded>,
    record: impl Fn(AnnState, Option<&'static str>),
) -> Result<Vec<(u64, f32)>> {
    let operation = &context.operation;
    let fetch = query.fetch;
    match ann.search_checked(vector, fetch, context.ann_search.as_ref(), || {
        operation.check()
    }) {
        Ok(AnnSearch::Exact(hits)) => {
            degrade(degraded, Degraded::ExactFallback);
            record(
                AnnState::Fallback,
                Some("upper layers revealed closer candidates"),
            );
            Ok(hits)
        }
        Ok(AnnSearch::Approximate(hits)) if hits.len() >= fetch => {
            #[cfg(debug_assertions)]
            ANN_SEARCHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            record(AnnState::Ready, None);
            Ok(hits)
        }
        Ok(AnnSearch::Approximate(hits)) => {
            eprintln!(
                "warning: ann returned {} candidates for fetch {fetch}; falling back to exact",
                hits.len()
            );
            degrade(degraded, Degraded::AnnInsufficient);
            record(
                AnnState::Fallback,
                Some("ann returned fewer candidates than the window"),
            );
            operation.check()?;
            stream_exact(context, source, query.index, model_id, vector, fetch)
        }
        Err(err) => {
            operation.check()?;
            eprintln!("warning: ann search failed: {err}; falling back to exact");
            degrade(degraded, Degraded::AnnError);
            record(AnnState::Fallback, Some("ann search failed"));
            stream_exact(context, source, query.index, model_id, vector, fetch)
        }
    }
}

/// Debug-only counter: how many dense lookups the ANN tier actually *served*
/// (a consultation that fell back to exact is not counted).
/// Integration tests use it to prove the read path took the ANN branch rather
/// than silently falling back to exact (Delta 0.3).
#[cfg(debug_assertions)]
static ANN_SEARCHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Test-only ANN read-path counter; absent in release builds.
#[cfg(debug_assertions)]
#[doc(hidden)]
#[must_use]
pub fn ann_search_count() -> u64 {
    ANN_SEARCHES.load(std::sync::atomic::Ordering::Relaxed)
}

/// Exact scoped dense scan: SQL is reacquired only to capture bounded hash
/// pages, and is dropped before any vector-cache IO. The original generation
/// is checked even for pages whose vectors are missing.
fn scoped_dense<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    admit: &impl Fn() -> Result<Guard>,
    query: DenseQuery<'_>,
    scope: &DocumentScope,
) -> Result<Vec<(u64, f32)>> {
    if scope.documents().is_empty() {
        return Ok(Vec::new());
    }
    let Some(embedder) = context.stages.embedder.as_deref() else {
        return Ok(Vec::new());
    };
    let fresh;
    let vector = if let Some(vector) = query.vector {
        vector
    } else {
        fresh = context.dense.query_embedding(
            embedder,
            query.text,
            context.operation.cancellation(),
        )?;
        &fresh
    };
    context.operation.check()?;
    let mut cache = context
        .dense
        .vector_source(context.project.id)
        .connect(context.cache)?;
    let mut top = dense::TopK::new(vector, query.fetch)?;
    let dimension = query.index.catalog_generation().map(|_| vector.len());
    for documents in scope.documents().chunks(repo::BATCH_KEYS) {
        let mut after = (0_i64, 0_u32);
        loop {
            context.operation.check()?;
            let hashes = in_read_phase(context, source, admit, |reader, index| {
                let transaction = reader
                    .connection()
                    .unchecked_transaction()
                    .map_err(repo::db_error)?;
                require_search_index(index, Some(query.index))?;
                let hashes = crate::search::scope::hash_page(
                    &transaction,
                    context.project.id,
                    documents,
                    after,
                    &context.operation,
                )?;
                transaction.commit().map_err(repo::db_error)?;
                Ok(hashes)
            })?;
            if let Some((id, _)) = hashes.chunks.last() {
                after = chunk_id_parts(*id);
            }
            cache.visit_page(
                embedder.model_id(),
                &hashes.chunks,
                dimension,
                |id, vector| {
                    context.operation.check()?;
                    if let Some(vector) = vector {
                        top.push(id, vector)?;
                    }
                    Ok(())
                },
            )?;
            if !hashes.more {
                break;
            }
        }
    }
    Ok(top.finish())
}

fn stream_exact(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    index: ProjectIndex,
    model_id: &str,
    vector: &[f32],
    fetch: usize,
) -> Result<Vec<(u64, f32)>> {
    let metadata = capture_dense(source, context.project, index)?;
    stream_hashes(context, index, model_id, metadata.chunks(), vector, fetch)
}

fn stream_hashes(
    context: &SearchContext<'_>,
    index: ProjectIndex,
    model_id: &str,
    hashes: &[(u64, String)],
    vector: &[f32],
    fetch: usize,
) -> Result<Vec<(u64, f32)>> {
    let mut cache = context
        .dense
        .vector_source(context.project.id)
        .connect(context.cache)?;
    let dimension = index.catalog_generation().map(|_| vector.len());
    let rows = hashes.iter().filter_map(move |(chunk_id, hash)| {
        let value = match dimension {
            Some(dimension) => cache.get_for_dimension(model_id, hash, dimension),
            None => cache.get(model_id, hash),
        };
        match value {
            Ok(Some(vector)) => Some(Ok((*chunk_id, vector))),
            Ok(None) => None,
            Err(err) => Some(Err(err)),
        }
    });
    dense::top_k_iter(vector, rows, fetch)
}

/// Compatibility search with resolved hybrid stages and candidate window.
/// Resolves the standalone owner's payload policy for this invocation; the
/// daemon and direct CLI use [`search_docs_in`] with their explicit policy.
///
/// # Errors
/// Returns [`Error::Query`] for invalid queries, [`Error::Project`] when the
/// project is not indexed, and [`Error::Protocol`] for malformed arguments
/// (including `rerank=true` when the project has no rerank stage).
pub fn search_docs_with(
    stages: &HybridStages,
    dense: &DenseCache,
    db: &Db,
    cache: &Path,
    project: &Project,
    args: &Value,
    window: u32,
) -> Result<Value> {
    // Explicit standalone adapter. Production passes its resolved policy and
    // shared admission via search_docs_in instead of constructing a budget here.
    let policy = crate::search::settings::standalone()?;
    let budget = PayloadBudget::new(policy.settings().clone())?;
    let operation = SearchOperation::new(
        policy.settings(),
        std::time::Instant::now(),
        Cancellation::new(),
    )?;
    search_docs_in(
        &SearchContext {
            stages,
            dense,
            cache,
            project,
            window,
            ann_search: None,
            payload_budget: &budget,
            operation,
        },
        db,
        args,
    )
}

/// Explicit resources for a search; no component fills missing policy fields.
pub struct SearchContext<'a> {
    /// Stages belonging to the captured project configuration.
    pub stages: &'a HybridStages,
    /// Shared query/vector cache.
    pub dense: &'a DenseCache,
    /// Owning cache root.
    pub cache: &'a Path,
    /// Bound project snapshot.
    pub project: &'a Project,
    /// Complete resolved candidate window.
    pub window: u32,
    /// Traversal policy of the captured project configuration.
    pub ann_search: Option<crate::hybrid::ann_settings::AnnSearchSettings>,
    /// Daemon-shared or direct invocation payload allowance.
    pub payload_budget: &'a PayloadBudget,
    /// Original deadline and cooperative cancellation for this invocation.
    pub operation: SearchOperation,
}

/// Search using explicit admission and cancellation. Response stages consume
/// one owned SQL payload; the caller currently controls the preparation Db.
///
/// # Errors
/// Returns query/project/protocol errors as in [`search_docs_with`], payload
/// admission failures, storage errors and cooperative cancellation.
pub fn search_docs_in(context: &SearchContext<'_>, db: &Db, args: &Value) -> Result<Value> {
    search_docs_from(context, MetadataSource::Borrowed(db), args, || Ok(()))
}

/// Search through short metadata phases and explicit configuration admission.
/// Providers and flight followers never retain an SQL/preparation/file lease.
///
/// # Errors
/// As [`search_docs_in`], including stale revision/generation and pool admission.
pub fn search_docs_from<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    args: &Value,
    admit: impl Fn() -> Result<Guard>,
) -> Result<Value> {
    let settings = SearchRankingSettings::standalone()?;
    search_docs_with_ranking_settings(context, source, args, admit, settings)
}

#[derive(Clone, Copy)]
pub(super) struct SearchRankingSettings<'a> {
    lexical: LexicalSettings,
    rrf: RrfSettings,
    retrieval: RetrievalSettings,
    config: Option<&'a Config>,
}

impl SearchRankingSettings<'_> {
    fn standalone() -> Result<Self> {
        Ok(Self {
            lexical: lexical_settings::standalone()?,
            rrf: crate::hybrid::rrf::settings::standalone()?,
            retrieval: retrieval::standalone()?,
            config: None,
        })
    }
}

impl<'a> From<&'a Config> for SearchRankingSettings<'a> {
    fn from(config: &'a Config) -> Self {
        Self {
            lexical: config.lexical,
            rrf: config.rrf,
            retrieval: config.retrieval,
            config: Some(config),
        }
    }
}

pub(super) fn search_docs_with_ranking_settings<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    args: &Value,
    admit: impl Fn() -> Result<Guard>,
    settings: SearchRankingSettings<'_>,
) -> Result<Value> {
    match start_search(context, source, args, &admit, settings)? {
        SearchStart::Complete(value) => Ok(value),
        SearchStart::Prepared(start) => {
            prepare_with_query_vector(context, source, &admit, start, None)?.finish(context.stages)
        }
    }
}

#[allow(clippy::large_enum_variant)] // Keep successful search preparation allocation-free here.
pub(super) enum SearchStart {
    Complete(Value),
    Prepared(StartedSearch),
}
pub(super) struct StartedSearch {
    arguments: SearchArgs,
    active: ActiveStages,
    fetch: usize,
    lexical: LexicalSnapshot,
    rrf: RrfSettings,
    retrieval: RetrievalSettings,
    dense_started: std::time::Instant,
}
impl StartedSearch {
    pub(super) fn query(&self) -> Option<&str> {
        self.active
            .rrf_active
            .then_some(())
            .filter(|()| {
                !self
                    .lexical
                    .scope
                    .as_ref()
                    .is_some_and(|scope| scope.documents().is_empty())
            })
            .map(|()| self.arguments.query.as_str())
    }
}

pub(super) fn start_search<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    args: &Value,
    admit: impl Fn() -> Result<Guard>,
    settings: SearchRankingSettings<'_>,
) -> Result<SearchStart> {
    context.operation.check()?;
    if source.cache_root() != context.cache {
        return Err(Error::Admission {
            message: "search metadata belongs to a different cache root".to_owned(),
        });
    }
    context
        .dense
        .vector_source(context.project.id)
        .validate_root(context.cache)?;
    let catalog = source.has_generation_catalog();
    if !catalog {
        ensure_indexed(context.project)?;
    }
    let arguments = parse_search_args(args, settings.retrieval)?;
    if arguments.chunk_ref && !catalog {
        return Err(chunk_ref::unavailable());
    }
    if arguments.limit == 0 {
        if !arguments.explain && !catalog {
            return Ok(SearchStart::Complete(Value::Array(Vec::new())));
        }
        return in_read_phase(context, source, &admit, |reader, index| {
            verify_index_recipe(&reader, settings.config, context.stages)?;
            if !arguments.explain {
                return Ok(Value::Array(Vec::new()));
            }
            empty_response(
                index,
                filters_of(
                    arguments.dedupe,
                    arguments.n_per_doc,
                    arguments.path_prefix.as_deref(),
                    &arguments.tags,
                ),
                &context.operation,
            )
        })
        .map(SearchStart::Complete);
    }
    let (active, fetch) = search_plan(
        context.stages,
        &arguments,
        context.window,
        settings.retrieval,
    )?;
    let lexical = lexical_snapshot(context, source, &admit, &arguments, fetch, settings, active)?;
    Ok(SearchStart::Prepared(StartedSearch {
        arguments,
        active,
        fetch,
        lexical,
        rrf: settings.rrf,
        retrieval: settings.retrieval,
        dense_started: std::time::Instant::now(),
    }))
}

/// No Db, SQL transaction, index handle or filesystem lease can escape capture.
pub(super) struct PreparedSearch {
    payload: OwnedPayload,
    chunk_binding: Option<ChunkBinding>,
    arguments: SearchArgs,
    ordered: Vec<(u64, f32)>,
    active: ActiveStages,
    stage_ms: Vec<(Stage, u64)>,
    degraded: Vec<Degraded>,
    operation: SearchOperation,
    fetch: usize,
    refill: Option<Refill>,
}

#[cfg(feature = "hybrid-remote")]
pub(super) struct RerankInput {
    pub(super) query: std::sync::Arc<str>,
    pub(super) documents: std::sync::Arc<[String]>,
    pub(super) reservation: std::sync::Arc<crate::search::budget::PayloadPermit>,
}

impl PreparedSearch {
    #[cfg(feature = "hybrid-remote")]
    pub(super) fn remote_rerank_input(
        &self,
        budget: &PayloadBudget,
        model_bytes: usize,
    ) -> Result<Option<RerankInput>> {
        self.operation.check()?;
        if !self.active.rerank_active || self.ordered.is_empty() {
            return Ok(None);
        }
        let documents = self.payload.rerank_documents()?;
        let overflow = || Error::Admission {
            message: "remote rerank input byte charge overflow".to_owned(),
        };
        let text_bytes = documents.iter().try_fold(
            self.arguments
                .query
                .len()
                .checked_add(model_bytes)
                .ok_or_else(overflow)?,
            |bytes, document| bytes.checked_add(document.len()).ok_or_else(overflow),
        )?;
        // Rig projection can overlap three raw owners with two encoded bodies
        // (six bytes per source byte); later reqwest body copying is smaller.
        // Include the caller/Rig clone and serde Value array metadata too.
        let metadata = std::mem::size_of::<String>() * 3
            + std::mem::size_of::<Value>()
            + std::mem::size_of::<(usize, f32)>() * 2
            + 6;
        let envelope =
            br#"{"model":"","query":"","documents":[],"top_n":18446744073709551615}"#.len() * 2;
        let extra = text_bytes
            .checked_mul(15)
            .and_then(|bytes| {
                documents
                    .len()
                    .checked_mul(metadata)
                    .and_then(|records| bytes.checked_add(records))
            })
            .and_then(|bytes| bytes.checked_add(envelope + std::mem::size_of::<RerankInput>()))
            .ok_or_else(overflow)?;
        let extra = u64::try_from(extra).map_err(|_| overflow())?;
        let reservation =
            std::sync::Arc::new(budget.reserve_additional(self.payload.retained_bytes(), extra)?);
        // Every retained copy is made only after both request and aggregate admission.
        Ok(Some(RerankInput {
            query: std::sync::Arc::from(self.arguments.query.as_str()),
            documents: std::sync::Arc::from(documents.to_vec()),
            reservation,
        }))
    }

    #[cfg(feature = "hybrid-remote")]
    pub(super) fn finish_with_rerank(
        mut self,
        ranked: Vec<(usize, f32)>,
        elapsed: u64,
    ) -> Result<Value> {
        self.operation.check()?;
        if self.active.rerank_active {
            reorder_rerank(&mut self.ordered, ranked);
            self.stage_ms.push((Stage::Rerank, elapsed));
        }
        self.finalize()
    }

    pub(super) fn finish(mut self, stages: &HybridStages) -> Result<Value> {
        self.operation.check()?;
        if self.active.rerank_active {
            let started = std::time::Instant::now();
            apply_rerank(
                stages,
                &self.payload,
                &self.arguments.query,
                &mut self.ordered,
            )?;
            self.stage_ms.push((Stage::Rerank, elapsed_ms(started)));
        }
        self.finalize()
    }

    fn finalize(mut self) -> Result<Value> {
        self.operation.check()?;
        let post = apply_post_filter(
            &self.payload,
            &mut self.ordered,
            self.arguments.dedupe,
            self.arguments.n_per_doc,
            self.arguments.path_prefix.as_deref(),
            &self.arguments.tags,
        );
        self.ordered.truncate(self.arguments.limit);
        let rows = build_rows(
            &self.payload,
            self.ordered,
            self.arguments.snippet,
            self.chunk_binding,
        );
        self.operation.check()?;
        if !self.arguments.explain {
            return Ok(Value::Array(rows));
        }
        let meta = build_meta(
            self.active,
            self.stage_ms,
            self.degraded,
            post,
            elapsed_ms(self.operation.started_at()),
            self.fetch,
            self.payload.generation(),
        );
        let mut response = meta::envelope_with_queue(&rows, &meta, self.operation.queue_ms());
        if let Some(refill) = self.refill {
            response["meta"]["refill"] = refill.to_json(rows.len(), self.arguments.limit);
        }
        Ok(response)
    }
}

fn search_plan(
    stages: &HybridStages,
    args: &SearchArgs,
    window: u32,
    retrieval: RetrievalSettings,
) -> Result<(ActiveStages, usize)> {
    let rrf_active = stages.ranking == Ranking::Rrf;
    if rrf_active && stages.embedder.is_none() {
        return Err(Error::internal(
            "search_docs: rrf ranking requires the embedding stage (FR-17)",
        ));
    }
    let rerank_active = args.rerank.unwrap_or(stages.reranker.is_some());
    if args.rerank == Some(true) && stages.reranker.is_none() {
        return Err(Error::Protocol {
            message: "search_docs: rerank=true but hybrid rerank is not enabled for this project"
                .to_owned(),
        });
    }
    let fetch = if rerank_active || rrf_active {
        // Ordinary base pool; document caps may refill before one rerank.
        args.limit.max(window as usize).min(MAX_HITS)
    } else if args.dedupe == Dedupe::Path {
        retrieval.lexical_cap_window(args.limit)
    } else {
        args.limit
    };
    Ok((
        ActiveStages {
            rerank_active,
            rrf_active,
        },
        fetch,
    ))
}

pub(super) fn snapshot_info(
    db: &Db,
    project: &Project,
    expected: Option<ProjectIndex>,
) -> Result<ProjectIndex> {
    let current = registry::project_by_id(db, project.id)?.ok_or_else(|| Error::Project {
        message: format!("project {} disappeared from the registry", project.id),
        instruction: Some("retry search".to_owned()),
    })?;
    ensure_indexed(&current)?;
    if current.canonical_root != project.canonical_root {
        return Err(Error::Project {
            message: "project binding changed before search preparation".to_owned(),
            instruction: Some("register the session again".to_owned()),
        });
    }
    let index = ProjectIndex::legacy(
        current.id,
        repo::index_generation(db.connection(), current.id)?,
    )?;
    require_search_index(index, expected)?;
    if repo::has_pending_docs(db.connection(), project.id)? {
        return Err(Error::Project {
            message: "project has an incomplete index update".to_owned(),
            instruction: Some(
                "run `docsbase index` to complete the index before searching".to_owned(),
            ),
        });
    }
    Ok(index)
}

fn require_search_index(index: ProjectIndex, expected: Option<ProjectIndex>) -> Result<()> {
    if expected.is_some_and(|expected| expected != index) {
        return Err(Error::Project {
            message: "project generation changed during search preparation".to_owned(),
            instruction: Some("retry search".to_owned()),
        });
    }
    Ok(())
}

fn in_read_phase<'a, T, Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'a>,
    admit: &impl Fn() -> Result<Guard>,
    work: impl FnOnce(ProjectReader<'a>, ProjectIndex) -> Result<T>,
) -> Result<T> {
    context.operation.check()?;
    let reader = source.acquire(&context.operation)?;
    context.operation.check()?;
    let _revision = admit()?;
    context.operation.check()?;
    if reader.has_generation_catalog() {
        return with_catalog_pair(reader, context.project, |reader, local, index| {
            context.operation.check()?;
            work(ProjectReader::new(reader, local), index)
        });
    }
    lifecycle::with_project_read_lease(context.cache, context.project.id, || {
        context.operation.check()?;
        let index = snapshot_info(&reader, context.project, None)?;
        work(ProjectReader::new(reader, None), index)
    })
}

// Shared cold/fallback metadata has no caller deadline/token. Its immediate
// prepared admission cannot cancel live peers when a flight leader expires.
pub(super) fn capture_dense(
    source: MetadataSource<'_>,
    project: &Project,
    index: ProjectIndex,
) -> Result<DenseMetadata> {
    let reader = source.try_acquire()?;
    let root = source.cache_root();
    if reader.has_generation_catalog() {
        return with_catalog_pair(reader, project, |registry, local, current| {
            require_search_index(current, Some(index))?;
            let reader = ProjectReader::new(registry, local);
            DenseMetadata::capture_bound(root, reader.connection(), current)
        });
    }
    lifecycle::with_project_read_lease(root, project.id, || {
        let current = snapshot_info(&reader, project, Some(index))?;
        DenseMetadata::capture_bound(root, reader.connection(), current)
    })
}

struct LexicalSnapshot {
    active: ActiveStages,
    index: ProjectIndex,
    settings: LexicalSettings,
    hits: Vec<(u64, f32)>,
    elapsed_ms: u64,
    scope: Option<DocumentScope>,
}

fn lexical_snapshot<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    admit: &impl Fn() -> Result<Guard>,
    arguments: &SearchArgs,
    fetch: usize,
    settings: SearchRankingSettings<'_>,
    active: ActiveStages,
) -> Result<LexicalSnapshot> {
    in_read_phase(context, source, admit, |reader, index| {
        let started = std::time::Instant::now();
        verify_index_recipe(&reader, settings.config, context.stages)?;
        let transaction = reader
            .connection()
            .unchecked_transaction()
            .map_err(repo::db_error)?;
        let scope = if arguments.path_prefix.is_some() || !arguments.tags.is_empty() {
            Some(DocumentScope::capture(
                &transaction,
                ScopeRequest {
                    project: context.project.id,
                    prefix: arguments.path_prefix.as_deref(),
                    tags: &arguments.tags,
                    dense: context.stages.ranking == Ranking::Rrf,
                },
                context.payload_budget,
                &context.operation,
            )?)
        } else {
            None
        };
        transaction.commit().map_err(repo::db_error)?;
        let dir = reader.tantivy_dir(index)?;
        drop(reader);
        let hits = lexical_hits(
            context,
            &dir,
            arguments,
            fetch,
            scope.as_ref(),
            settings.lexical,
            active,
        )?;
        Ok(LexicalSnapshot {
            active,
            index,
            settings: settings.lexical,
            hits,
            elapsed_ms: elapsed_ms(started),
            scope,
        })
    })
}

fn verify_index_recipe(
    reader: &ProjectReader<'_>,
    config: Option<&Config>,
    stages: &HybridStages,
) -> Result<()> {
    if stages.ranking == Ranking::Rrf
        && let Some(embedder) = &stages.embedder
    {
        reader.require_embedding(embedder.model_id())?;
    }
    let Some(sealed) = reader.index_recipe() else {
        return Ok(());
    };
    let config = config.ok_or_else(|| Error::Admission {
        message: "published v5 search requires a resolved project configuration".into(),
    })?;
    if sealed != crate::index::outcome::recipe_id(config) {
        return Err(Error::Project {
            message: "published index recipe does not match the configured project".into(),
            instruction: Some("publish a generation built with the current configuration".into()),
        });
    }
    Ok(())
}

fn lexical_hits(
    context: &SearchContext<'_>,
    dir: &Path,
    arguments: &SearchArgs,
    fetch: usize,
    scope: Option<&DocumentScope>,
    settings: LexicalSettings,
    active: ActiveStages,
) -> Result<Vec<(u64, f32)>> {
    let index = ReadIndex::open_with_settings(dir, settings)?;
    let hits = if active.rrf_active || active.rerank_active {
        index.search_candidates(
            &arguments.query,
            fetch,
            arguments.query_mode,
            scope.map(DocumentScope::documents),
        )?
    } else if let Some(scope) = scope {
        index.search_scoped(
            &arguments.query,
            fetch,
            arguments.query_mode,
            scope.documents(),
        )?
    } else {
        index.search_with_mode(&arguments.query, fetch, arguments.query_mode)?
    };
    context.operation.check()?;
    Ok(hits
        .into_iter()
        .map(|hit| (hit.chunk_id, hit.score))
        .collect())
}

fn lexical_refill<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    admit: &impl Fn() -> Result<Guard>,
    arguments: &SearchArgs,
    fetch: usize,
    snapshot: &LexicalSnapshot,
) -> Result<Vec<(u64, f32)>> {
    in_read_phase(context, source, admit, |reader, index| {
        require_search_index(index, Some(snapshot.index))?;
        let dir = reader.tantivy_dir(index)?;
        drop(reader);
        lexical_hits(
            context,
            &dir,
            arguments,
            fetch,
            snapshot.scope.as_ref(),
            snapshot.settings,
            snapshot.active,
        )
    })
}

fn dense_for_scope<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    admit: &impl Fn() -> Result<Guard>,
    query: DenseQuery<'_>,
    scope: Option<&DocumentScope>,
    degraded: &mut Vec<Degraded>,
) -> Result<Vec<(u64, f32)>> {
    if let Some(scope) = scope {
        scoped_dense(context, source, admit, query, scope)
    } else {
        dense_candidates(context, source, admit, query, degraded)
    }
}

#[cfg(test)]
fn prepare_search<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    admit: &impl Fn() -> Result<Guard>,
    arguments: SearchArgs,
) -> Result<PreparedSearch> {
    let settings = SearchRankingSettings::standalone()?;
    let (active, fetch) = search_plan(
        context.stages,
        &arguments,
        context.window,
        settings.retrieval,
    )?;
    let lexical = lexical_snapshot(context, source, admit, &arguments, fetch, settings, active)?;
    prepare_with_query_vector(
        context,
        source,
        admit,
        StartedSearch {
            arguments,
            active,
            fetch,
            lexical,
            rrf: settings.rrf,
            retrieval: settings.retrieval,
            dense_started: std::time::Instant::now(),
        },
        None,
    )
}

pub(super) fn prepare_with_query_vector<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    admit: &impl Fn() -> Result<Guard>,
    start: StartedSearch,
    vector: Option<&[f32]>,
) -> Result<PreparedSearch> {
    context.operation.check()?;
    let StartedSearch {
        arguments,
        active,
        mut fetch,
        mut lexical,
        ..
    } = start;
    let mut refill = Refill::new(
        &arguments,
        fetch,
        context.payload_budget.settings().dedupe_max_candidates,
        active.rrf_active,
        start.retrieval,
    );
    let mut bm25_ms = lexical.elapsed_ms;
    let mut stage_ms = Vec::with_capacity(4);
    let mut degraded = Vec::new();
    if !active.rerank_active && context.stages.reranker.is_some() {
        degrade(&mut degraded, Degraded::NoRerankStage);
    }
    context.operation.check()?;
    let dense_hits = if active.rrf_active {
        let query = DenseQuery {
            text: &arguments.query,
            vector,
            index: lexical.index,
            // One frozen source: no repeated full-vector scans or changing ANN
            // membership as lexical/fusion prefixes grow.
            fetch: refill.as_ref().map_or(fetch, Refill::ceiling),
        };
        let hits = dense_for_scope(
            context,
            source,
            admit,
            query,
            lexical.scope.as_ref(),
            &mut degraded,
        )?;
        stage_ms.push((Stage::Dense, elapsed_ms(start.dense_started)));
        hits
    } else {
        Vec::new()
    };
    let mut fusion_ms = 0_u64;
    let ordered = loop {
        context.operation.check()?;
        let mut ordered = if active.rrf_active {
            let started = std::time::Instant::now();
            let fused = rrf_merge_with_settings(
                &lexical.hits,
                &dense_hits[..fetch.min(dense_hits.len())],
                start.rrf,
            );
            fusion_ms = fusion_ms.saturating_add(elapsed_ms(started));
            fused
        } else {
            lexical.hits.clone()
        };
        let exhausted = lexical.hits.len() < fetch
            && (!active.rrf_active || dense_hits.len() < fetch)
            && ordered.len() <= fetch;
        let next = if let Some(refill) = &mut refill {
            refill.select(&mut ordered, fetch)?;
            refill.next(&ordered, &arguments, fetch, exhausted)
        } else {
            ordered.truncate(fetch);
            None
        };
        let Some(next) = next else { break ordered };
        fetch = next;
        let started = std::time::Instant::now();
        lexical.hits = lexical_refill(context, source, admit, &arguments, fetch, &lexical)?;
        bm25_ms = bm25_ms.saturating_add(elapsed_ms(started));
    };
    stage_ms.insert(0, (Stage::Bm25, bm25_ms));
    if active.rrf_active {
        stage_ms.push((Stage::Rrf, fusion_ms));
    }
    // Preparation and final payload allowances never overlap per request.
    drop(lexical.scope);
    let (payload, chunk_binding) = capture_search_payload(
        context,
        source,
        admit,
        lexical.index,
        &ordered,
        active,
        &arguments,
    )?;
    context.operation.check()?;
    Ok(PreparedSearch {
        payload,
        chunk_binding,
        arguments,
        ordered,
        active,
        stage_ms,
        degraded,
        operation: context.operation.clone(),
        fetch,
        refill,
    })
}

fn capture_search_payload<Guard>(
    context: &SearchContext<'_>,
    source: MetadataSource<'_>,
    admit: &impl Fn() -> Result<Guard>,
    index: ProjectIndex,
    ordered: &[(u64, f32)],
    active: ActiveStages,
    arguments: &SearchArgs,
) -> Result<(OwnedPayload, Option<ChunkBinding>)> {
    let ids: Vec<_> = ordered.iter().map(|(id, _)| *id).collect();
    let mut payload = in_read_phase(context, source, admit, |reader, current| {
        require_search_index(current, Some(index))?;
        OwnedPayload::capture(
            &reader,
            PayloadRequest {
                cache_root: context.cache,
                project_id: context.project.id,
                generation: index.content_revision(),
                chunk_ids: &ids,
                include_text: active.rerank_active || arguments.snippet,
                include_filter_metadata: arguments.path_prefix.is_some()
                    || !arguments.tags.is_empty(),
            },
            context.payload_budget,
            context.operation.cancellation(),
        )
    })?;
    let chunk_binding = if arguments.chunk_ref {
        let binding = index.chunk_binding().ok_or_else(chunk_ref::unavailable)?;
        payload.charge_chunk_references(ordered.len().min(arguments.limit))?;
        Some(binding)
    } else {
        None
    };
    Ok((payload, chunk_binding))
}

/// Global query-vector cache counters (`search-cost` FR-4). A caller that
/// cannot see the daemon's cache reports zeroes rather than pretending.
fn query_cache_json(dense: Option<&DenseCache>) -> Value {
    let Some(dense) = dense else {
        return json!({ "hits": 0, "misses": 0, "entries": 0, "bytes": 0 });
    };
    let stats = dense.query_cache_stats();
    json!({
        "hits": stats.hits,
        "misses": stats.misses,
        "entries": stats.entries,
        "bytes": stats.bytes,
    })
}

/// ANN tier state as the daemon last saw it (FR-5/FR-6): the last recorded
/// outcome when there is one, otherwise the config/absence tells the story.
pub(super) fn ann_state(dense: Option<&DenseCache>, project_id: i64, hybrid_on: bool) -> Value {
    let Some(dense) = dense else {
        // CLI direct mode: the outcome record lives in the daemon process.
        return ann_state_json((AnnState::Unknown, Some("daemon not running")), None);
    };
    ann_state_json(
        classified_ann_state(dense, project_id, hybrid_on),
        dense.ann_snapshot(project_id),
    )
}

pub(super) fn ann_state_json(
    (state, reason): (AnnState, Option<&'static str>),
    snapshot: Option<(usize, u64)>,
) -> Value {
    let (vectors, bytes) = snapshot.map_or((Value::Null, Value::Null), |(count, bytes)| {
        (json!(count), json!(bytes))
    });
    json!({
        "state": state.as_str(),
        "vectors": vectors,
        "estimated_bytes": bytes,
        "reason": reason.map_or(Value::Null, Value::from),
    })
}

/// Shared safe classification for daemon status and the local panel.
pub(super) fn classified_ann_state(
    dense: &DenseCache,
    project_id: i64,
    hybrid_on: bool,
) -> (AnnState, Option<&'static str>) {
    classify_ann_outcome(dense, dense.outcome(project_id), hybrid_on)
}

pub(super) fn classify_ann_outcome(
    dense: &DenseCache,
    outcome: Option<crate::hybrid::meta::AnnOutcome>,
    hybrid_on: bool,
) -> (AnnState, Option<&'static str>) {
    match outcome {
        Some(outcome) if outcome.is_stale_after(dense.limits().ann_lifetimes.outcome_ttl()) => (
            AnnState::Stale,
            Some("last search is older than configured TTL"),
        ),
        Some(outcome) => (outcome.state, outcome.reason),
        None if !hybrid_on => (AnnState::Disabled, Some("hybrid off")),
        None => (AnnState::Loading, Some("no search yet")),
    }
}

/// Records a degradation once (order preserved, no duplicates).
fn degrade(degraded: &mut Vec<Degraded>, reason: Degraded) {
    if !degraded.contains(&reason) {
        degraded.push(reason);
    }
}

/// Citation rows use only the captured payload, in final ranking order.
fn build_rows(
    payload: &OwnedPayload,
    ordered: Vec<(u64, f32)>,
    snippet: bool,
    binding: Option<ChunkBinding>,
) -> Vec<Value> {
    let mut rows = Vec::with_capacity(ordered.len());
    for (chunk_id, score) in ordered {
        let Some(citation) = payload.citation(chunk_id) else {
            continue;
        };
        let preview = if snippet {
            let Some(text) = payload.chunk_text(chunk_id) else {
                continue;
            };
            Some(snippet_of(text))
        } else {
            None
        };
        rows.push(json!(crate::ipc::panel::SearchHit {
            chunk_id,
            chunk_ref: binding.map(|binding| binding.reference(chunk_id)),
            path: citation.path.clone(),
            heading_path: citation.heading_path.clone(),
            lines: [citation.line_start, citation.line_end],
            score,
            snippet: preview.as_ref().map(|(text, _)| text.clone()),
            snippet_truncated: preview.map(|(_, truncated)| truncated),
        }));
    }
    rows
}

/// Post-filter over the candidate window (`search-ux` FR-2…FR-5): path prefix,
/// then frontmatter tags, then the per-document cap. Order of the survivors is
/// preserved because `retain` only drops.
fn apply_post_filter(
    payload: &OwnedPayload,
    ordered: &mut Vec<(u64, f32)>,
    dedupe: Dedupe,
    n_per_doc: usize,
    path_prefix: Option<&str>,
    tags: &[String],
) -> PostFilterOutcome {
    let filters = filters_of(dedupe, n_per_doc, path_prefix, tags);
    let mut trimmed = TrimmedMeta::default();
    if path_prefix.is_some() || !tags.is_empty() {
        ordered.retain(|(chunk_id, _)| {
            let doc_id = chunk_id_parts(*chunk_id).0;
            let Some(meta) = payload.doc_meta(doc_id) else {
                // A vanished document cannot be returned or evaluated by a
                // path/tag filter; it is not a filter rejection (issue #62).
                return false;
            };
            let keep = path_prefix
                .as_ref()
                .is_none_or(|prefix| meta.rel_path.starts_with(prefix))
                && (tags.is_empty() || has_tags(meta.frontmatter_json.as_deref(), tags));
            if !keep {
                trimmed.filtered_out += 1;
            }
            keep
        });
    }
    if dedupe == Dedupe::Path {
        let mut per_doc: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
        ordered.retain(|(chunk_id, _)| {
            let doc_id = chunk_id_parts(*chunk_id).0;
            let seen = per_doc.entry(doc_id).or_insert(0);
            if *seen >= n_per_doc {
                trimmed.deduped += 1;
                false
            } else {
                *seen += 1;
                true
            }
        });
    }
    PostFilterOutcome { filters, trimmed }
}

/// Requested post-filters, as reported in `meta.filters` (FR-5).
fn filters_of(
    dedupe: Dedupe,
    n_per_doc: usize,
    path_prefix: Option<&str>,
    tags: &[String],
) -> FiltersMeta {
    FiltersMeta {
        path_prefix: path_prefix.map(str::to_owned),
        tags: tags.to_vec(),
        dedupe: (dedupe == Dedupe::Path).then_some("path"),
        n_per_doc: (dedupe == Dedupe::Path).then_some(n_per_doc),
    }
}

pub use crate::search::retrieval::DEFAULT_POST_FILTER_OVERSCAN as SEARCH_UX_OVERSCAN;

/// Upper bound for `n_per_doc` (`search-ux` FR-2).
pub const MAX_CHUNKS_PER_DOC: u64 = retrieval::MAX_CHUNKS_PER_DOC as u64;

/// Longest snippet returned to a caller (`search-ux` FR-1).
pub const SNIPPET_MAX_CHARS: usize = 240;

/// Prefix of `text` at a char boundary, and whether it was cut (`search-ux`
/// FR-1). `char_indices` keeps multi-byte characters and `\r\n` intact.
fn snippet_of(text: &str) -> (String, bool) {
    match text.char_indices().nth(SNIPPET_MAX_CHARS) {
        Some((cut, _)) => {
            // Do not tear a CRLF pair: if the cut lands right after `\r` and the
            // next character is `\n`, drop the `\r` (it is one byte, so the
            // boundary stays a char boundary).
            let cut = if text[..cut].ends_with('\r') && text[cut..].starts_with('\n') {
                cut - 1
            } else {
                cut
            };
            (text[..cut].to_owned(), true)
        }
        None => (text.to_owned(), false),
    }
}

/// Milliseconds elapsed since `start`, saturating instead of wrapping.
fn elapsed_ms(start: std::time::Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// Post-filter keys of `search_docs` (`search-ux` FR-2…FR-4), validated in one
/// place so the search body stays about searching.
struct PostFilterArgs {
    dedupe: Dedupe,
    n_per_doc: usize,
    path_prefix: Option<String>,
    tags: Vec<String>,
}

fn parse_post_filter(args: &Value, settings: RetrievalSettings) -> Result<PostFilterArgs> {
    let dedupe = match args.get("dedupe") {
        None | Some(Value::Null) => settings.default_dedupe(),
        Some(value) => match value.as_str() {
            Some("none") => Dedupe::None,
            Some("path") => Dedupe::Path,
            _ => {
                return Err(Error::Protocol {
                    message: format!(
                        "search_docs: dedupe must be \"none\" or \"path\", got {value}"
                    ),
                });
            }
        },
    };
    let n_per_doc = match args.get("n_per_doc") {
        None | Some(Value::Null) => settings.default_n_per_doc(),
        Some(value) => {
            let raw = value.as_u64().ok_or_else(|| Error::Protocol {
                message: format!("search_docs: n_per_doc must be an integer, got {value}"),
            })?;
            usize::try_from(raw)
                .ok()
                .filter(|n| (1..=retrieval::MAX_CHUNKS_PER_DOC).contains(n))
                .ok_or_else(|| Error::Protocol {
                    message: format!(
                        "search_docs: n_per_doc must be 1..={MAX_CHUNKS_PER_DOC}, got {raw}"
                    ),
                })?
        }
    };
    // `null` means "unset", like every sibling key: only a real value demands
    // `dedupe: "path"`.
    if matches!(args.get("n_per_doc"), Some(value) if !value.is_null()) && dedupe != Dedupe::Path {
        return Err(Error::Protocol {
            message: "search_docs: n_per_doc requires dedupe = \"path\"".to_owned(),
        });
    }
    let path_prefix = match args.get("path_prefix") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let prefix = value.as_str().ok_or_else(|| Error::Protocol {
                message: format!("search_docs: path_prefix must be a string, got {value}"),
            })?;
            // An empty prefix matches everything: treat it as unset rather than
            // running the filter machinery for a no-op.
            (!prefix.is_empty()).then(|| prefix.to_owned())
        }
    };
    let tags = match args.get("tags") {
        None | Some(Value::Null) => Vec::new(),
        Some(value) => {
            let raw = value.as_array().ok_or_else(|| Error::Protocol {
                message: format!("search_docs: tags must be an array of strings, got {value}"),
            })?;
            let mut tags = Vec::with_capacity(raw.len());
            for tag in raw {
                let tag = tag.as_str().ok_or_else(|| Error::Protocol {
                    message: format!("search_docs: tags must contain strings, got {tag}"),
                })?;
                tags.push(tag.to_owned());
            }
            tags
        }
    };
    Ok(PostFilterArgs {
        dedupe,
        n_per_doc,
        path_prefix,
        tags,
    })
}

/// Parsed `search_docs` arguments: types are validated once, so the search body
/// stays about searching.
struct SearchArgs {
    query: String,
    query_mode: QueryMode,
    limit: usize,
    explain: bool,
    rerank: Option<bool>,
    snippet: bool,
    chunk_ref: bool,
    dedupe: Dedupe,
    n_per_doc: usize,
    path_prefix: Option<String>,
    tags: Vec<String>,
}

fn parse_search_args(args: &Value, settings: RetrievalSettings) -> Result<SearchArgs> {
    let query_mode = QueryMode::from_argument(args.get("query_mode"))?;
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Protocol {
            message: "search_docs: missing query".to_owned(),
        })?
        .to_owned();
    // Telemetry is opt-in: the default response stays the bare citation array
    // (FR-1/FR-7, spec `search-telemetry`).
    let explain = match args.get("explain") {
        None | Some(Value::Null) => false,
        Some(value) => value.as_bool().ok_or_else(|| Error::Protocol {
            message: format!("search_docs: explain must be a boolean, got {value}"),
        })?,
    };
    // Client-supplied limits are clamped: the top-k collector allocates
    // proportional to the request (final review C1). A wrong type is a
    // protocol error instead of a silent default.
    let limit = match args.get("limit") {
        None | Some(Value::Null) => settings.default_limit(),
        Some(value) => {
            let raw = value.as_u64().ok_or_else(|| Error::Protocol {
                message: format!("search_docs: limit must be a positive integer, got {value}"),
            })?;
            usize::try_from(raw).unwrap_or(usize::MAX).min(MAX_HITS)
        }
    };
    if let Some(scope) = args.get("scope")
        && scope.as_str() != Some("project")
    {
        return Err(Error::Protocol {
            message: format!("search_docs: scope must be \"project\", got {scope}"),
        });
    }
    let snippet = match args.get("snippet") {
        None | Some(Value::Null) => false,
        Some(value) => value.as_bool().ok_or_else(|| Error::Protocol {
            message: format!("search_docs: snippet must be a boolean, got {value}"),
        })?,
    };
    let rerank = match args.get("rerank") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_bool().ok_or_else(|| Error::Protocol {
            message: format!("search_docs: rerank must be a boolean, got {value}"),
        })?),
    };
    let PostFilterArgs {
        dedupe,
        n_per_doc,
        path_prefix,
        tags,
    } = parse_post_filter(args, settings)?;
    Ok(SearchArgs {
        query,
        query_mode,
        limit,
        explain,
        rerank,
        snippet,
        chunk_ref: chunk_ref::requested(args)?,
        dedupe,
        n_per_doc,
        path_prefix,
        tags,
    })
}

/// `limit = 0` answers without searching (FR-8): `[]`, or an envelope whose
/// `window` is `0` when telemetry was requested.
fn empty_response(
    index: ProjectIndex,
    filters: FiltersMeta,
    operation: &SearchOperation,
) -> Result<Value> {
    operation.check()?;
    let meta = SearchMeta {
        score_scale: ScoreScale::Bm25,
        stages: Vec::new(),
        total_ms: elapsed_ms(operation.started_at()),
        stage_ms: Vec::new(),
        window: 0,
        index_generation: index.content_revision(),
        degraded: Vec::new(),
        filters: Some(filters),
        trimmed: Some(TrimmedMeta::default()),
    };
    Ok(meta::envelope_with_queue(&[], &meta, operation.queue_ms()))
}

/// Which ranking stages actually ran this search.
#[derive(Clone, Copy)]
struct ActiveStages {
    rerank_active: bool,
    rrf_active: bool,
}

/// Filters applied to the window and what they dropped.
struct PostFilterOutcome {
    filters: FiltersMeta,
    trimmed: TrimmedMeta,
}

/// Telemetry for one search (FR-2). The scale and the stage list come from what
/// actually ran, never from the config: a `rerank: false` request on a project
/// with a stage answers in fused order, so the scale is `rrf`.
fn build_meta(
    active: ActiveStages,
    stage_ms: Vec<(Stage, u64)>,
    degraded: Vec<Degraded>,
    post: PostFilterOutcome,
    total_ms: u64,
    fetch: usize,
    index_generation: i64,
) -> SearchMeta {
    let ActiveStages {
        rerank_active,
        rrf_active,
    } = active;
    let PostFilterOutcome { filters, trimmed } = post;
    let score_scale = if rerank_active {
        ScoreScale::Rerank
    } else if rrf_active {
        ScoreScale::Rrf
    } else {
        ScoreScale::Bm25
    };
    let mut stages = vec![Stage::Bm25];
    if rrf_active {
        stages.push(Stage::Dense);
        stages.push(Stage::Rrf);
    }
    if rerank_active {
        stages.push(Stage::Rerank);
    }
    SearchMeta {
        score_scale,
        stages,
        total_ms,
        stage_ms,
        window: fetch,
        index_generation,
        degraded,
        filters: Some(filters),
        trimmed: Some(trimmed),
    }
}

/// `list_docs`: keyset-paginated documents of one project (FR-25).
///
/// `limit` defaults to 50; `cursor` is the `next_cursor` of the previous page.
/// A stable cursor is the last `rel_path` seen, so late inserts before it do
/// not shift the following pages.
///
/// # Errors
/// Returns [`Error::Project`] when the project is not indexed and
/// [`Error::Protocol`] for malformed arguments.
pub fn list_docs(db: &Db, project: &Project, args: &Value) -> Result<Value> {
    ensure_indexed(project)?;
    let limit = match args.get("limit") {
        None | Some(Value::Null) => 50,
        Some(value) => {
            value
                .as_u64()
                .filter(|limit| *limit > 0)
                .ok_or_else(|| Error::Protocol {
                    message: format!("list_docs: limit must be a positive integer, got {value}"),
                })?
        }
    };
    // Clamp exactly like `search_docs`: pagination allocates proportional to
    // the requested limit even though the store caps projects at 20k docs.
    let limit = usize::try_from(limit).unwrap_or(usize::MAX).min(MAX_HITS);
    let cursor = match args.get("cursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => Some(value.as_str()),
        Some(other) => {
            return Err(Error::Protocol {
                message: format!("list_docs: cursor must be a string, got {other}"),
            });
        }
    };
    let mut docs =
        repo::docs_overview_page(db.connection(), project.id, cursor, limit.saturating_add(1))?;
    let next_cursor = if docs.len() > limit {
        let last = docs[limit - 1].path.clone();
        docs.truncate(limit);
        Some(last)
    } else {
        None
    };
    let docs: Vec<Value> = docs
        .into_iter()
        .map(|doc| {
            json!({
                "path": doc.path,
                "title": doc.title,
                "size": doc.size,
                "chunks": doc.chunks,
            })
        })
        .collect();
    Ok(json!({ "project": project.name, "docs": docs, "next_cursor": next_cursor }))
}

/// `get_doc`: full document text for a path strictly inside the project root
/// (FR-23, FR-32; I4).
///
/// # Errors
/// Returns [`Error::Project`] when the path is absolute, escapes the root,
/// resolves through a symlink outside it, is not a markdown file, exceeds
/// [`Config::max_file_size`], or cannot be read.
pub fn get_doc(project: &Project, config: &Config, args: &Value) -> Result<Value> {
    let raw = args
        .get("path")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::Protocol {
            message: "get_doc: missing path".to_owned(),
        })?;
    let escape = || Error::Project {
        message: format!("path {raw:?} must stay inside the project root"),
        instruction: Some("pass a relative path of a markdown file".to_owned()),
    };
    if raw.is_empty() {
        return Err(escape());
    }
    let path = Path::new(raw);
    if path.is_absolute()
        || path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(escape());
    }
    let outside_root = || Error::Project {
        message: format!(
            "path {raw:?} resolves outside the project root {}",
            project.canonical_root.display()
        ),
        instruction: Some("symlinks leaving the root are rejected (FR-32)".to_owned()),
    };
    let joined = project.canonical_root.join(path);
    let canonical = joined.canonicalize().map_err(|err| Error::Project {
        message: format!("cannot open {raw:?}: {err}"),
        instruction: Some("check the path exists inside the project root".to_owned()),
    })?;
    if !crate::platform::paths::is_under(&canonical, &project.canonical_root) {
        return Err(outside_root());
    }
    if !canonical.is_file() {
        return Err(Error::Project {
            message: format!("{raw:?} is not a file"),
            instruction: None,
        });
    }
    if !canonical
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
    {
        return Err(Error::Project {
            message: format!("{raw:?} is not a markdown document"),
            instruction: Some("only `.md` documents are exposed".to_owned()),
        });
    }
    let metadata = std::fs::metadata(&canonical).map_err(|err| Error::Project {
        message: format!("cannot stat {}: {err}", canonical.display()),
        instruction: None,
    })?;
    if metadata.len() > config.max_file_size {
        return Err(Error::Project {
            message: format!(
                "{raw:?} is {} bytes, over max_file_size {}",
                metadata.len(),
                config.max_file_size
            ),
            instruction: Some(
                "raise max_file_size in .docsbase.toml to read larger documents".to_owned(),
            ),
        });
    }
    let file = std::fs::File::open(&canonical).map_err(|err| Error::Project {
        message: format!("cannot read {raw:?}: {err}"),
        instruction: None,
    })?;
    let mut content = String::new();
    std::io::Read::read_to_string(
        &mut std::io::Read::take(file, config.max_file_size.saturating_add(1)),
        &mut content,
    )
    .map_err(|err| Error::Project {
        message: format!("cannot read {raw:?}: {err}"),
        instruction: None,
    })?;
    if content.len() as u64 > config.max_file_size {
        return Err(Error::Project {
            message: "document grew beyond max_file_size while reading".into(),
            instruction: None,
        });
    }
    let rel = crate::index::walk::portable_rel(
        canonical
            .strip_prefix(&project.canonical_root)
            .unwrap_or(Path::new(raw)),
    );
    Ok(json!({
        "path": rel,
        "content": content,
        "size": content.len(),
        "lines": content.lines().count(),
    }))
}

/// `read_neighbors`: chunks around `chunk_id` inside its document (FR-24).
///
/// `before`/`after` default to 1 and are capped at [`NEIGHBOR_CAP`] each.
///
/// # Errors
/// Returns [`Error::Project`] for unknown chunk ids and [`Error::Protocol`]
/// for malformed arguments.
pub fn read_neighbors(db: &Db, project: &Project, args: &Value) -> Result<Value> {
    read_neighbors_bounded(db, project, args, None)
}

pub(crate) fn read_neighbors_bounded(
    db: &Db,
    project: &Project,
    args: &Value,
    maximum_row_bytes: Option<usize>,
) -> Result<Value> {
    ensure_indexed(project)?;
    let raw = args
        .get("chunk_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| Error::Protocol {
            message: format!(
                "read_neighbors: chunk_id must be a non-negative integer, got {:?}",
                args.get("chunk_id")
            ),
        })?;
    read_neighbor_rows(db, project, raw, args, maximum_row_bytes)
}

pub(super) fn read_neighbors_at(
    db: &Db,
    project: &Project,
    index: ProjectIndex,
    args: &Value,
    maximum_row_bytes: Option<usize>,
) -> Result<Value> {
    ensure_indexed(project)?;
    let binding = index.chunk_binding().ok_or_else(chunk_ref::unavailable)?;
    let chunk = binding.resolve(args)?;
    read_neighbor_rows(db, project, chunk, args, maximum_row_bytes)
}

fn read_neighbor_rows(
    db: &Db,
    project: &Project,
    raw: u64,
    args: &Value,
    maximum_row_bytes: Option<usize>,
) -> Result<Value> {
    let side = |key: &str| -> Result<i64> {
        match args.get(key) {
            None | Some(Value::Null) => Ok(1),
            Some(value) => {
                let parsed = value.as_u64().ok_or_else(|| Error::Protocol {
                    message: format!(
                        "read_neighbors: {key} must be a non-negative integer, got {value}"
                    ),
                })?;
                Ok(i64::try_from(parsed.min(NEIGHBOR_CAP)).unwrap_or(i64::MAX))
            }
        }
    };
    let before = side("before")?;
    let after = side("after")?;
    let (doc_id, seq) = chunk_id_parts(raw);
    let from = i64::from(seq).saturating_sub(before);
    let to = i64::from(seq).saturating_add(after);
    let rows = repo::chunk_window_bounded(
        db.connection(),
        project.id,
        doc_id,
        from,
        to,
        maximum_row_bytes,
    )?;
    if !rows.iter().any(|row| row.seq == seq) {
        return Err(Error::Project {
            message: format!("unknown chunk_id {raw} for project '{}'", project.name),
            instruction: Some("use search_docs to obtain chunk ids".to_owned()),
        });
    }
    let chunks: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            json!({
                "chunk_id": chunk_id(doc_id, row.seq),
                "seq": row.seq,
                "path": row.path,
                "heading_path": row.heading_path,
                "lines": [row.line_start, row.line_end],
                "kind": row.kind,
                "text": row.text,
            })
        })
        .collect();
    Ok(Value::Array(chunks))
}

/// Per-side cap for [`read_neighbors`] payloads.
pub const NEIGHBOR_CAP: u64 = 100;

/// `list_projects`: registry entries with statuses (FR-10, FR-25).
///
/// # Errors
/// Returns [`Error::Internal`] on `SQLite` failures.
pub fn list_projects(db: &Db) -> Result<Value> {
    list_projects_from(db, db, &registry::list_projects(db)?)
}

pub(super) fn list_projects_from(
    registry: &Db,
    metadata: &Db,
    selected: &[Project],
) -> Result<Value> {
    let mut projects = Vec::new();
    for project in selected {
        projects.push(project_entry(registry, metadata, project, None, false)?);
    }
    Ok(Value::Array(projects))
}

/// `status`: registry-wide snapshot with runtime counters and versions (FR-26).
///
/// # Errors
/// Returns [`Error::Internal`] on `SQLite` failures.
pub fn status(
    db: &Db,
    stats: &Stats,
    watchers: u64,
    restart_notice: Option<&str>,
    watching: &dyn Fn(i64) -> bool,
    coverage: &dyn Fn(&Project) -> Option<Coverage>,
    dense: Option<&DenseCache>,
) -> Result<Value> {
    status_for_projects(
        db,
        db,
        &registry::list_projects(db)?,
        stats,
        watchers,
        restart_notice,
        watching,
        coverage,
        dense,
    )
}

pub(crate) fn stopped_catalog_status(db: &Db) -> Result<Value> {
    use crate::store::project_index::{CatalogProjectInfo, catalog_project_info};

    let mut entries = Vec::new();
    let empty = repo::ProjectCounts { docs: 0, chunks: 0 };
    for mut registered in registry::list_projects(db)? {
        let selected = catalog_project_info(db, &registered, |_, _, _, _| ());
        let (project, counts, revision, unavailable) = match selected {
            Ok(Some(CatalogProjectInfo {
                project,
                counts,
                index,
                details: (),
            })) => (project, counts, index.content_revision(), None),
            Ok(None) => {
                registered.status = ProjectStatus::NotIndexed;
                (registered, empty, 0, None)
            }
            Err(error) if lifecycle::is_lease_conflict(&error) => {
                registered.status = ProjectStatus::Indexing;
                (registered, empty, 0, None)
            }
            Err(error @ Error::Project { .. }) => {
                registered.status = ProjectStatus::Error;
                (registered, empty, 0, Some(error.to_string()))
            }
            Err(error) => return Err(error),
        };
        let mut entry = project_entry_with_counts(db, &project, counts, Some(false), true)?;
        entry["root_state"] = json!(registry::root_state(&project.canonical_root).as_str());
        entry["index_generation"] = json!(revision);
        entry["embed_coverage"] = Value::Null;
        entry["ann"] = ann_state(None, project.id, false);
        if let Some(error) = unavailable {
            entry["last_error"] = json!(error);
        }
        entries.push(entry);
    }
    status_document(db, &entries, &Stats::default(), 0, None, None)
}

// The caller filters identities before any project/runtime/coverage callback.
#[allow(clippy::too_many_arguments)] // Existing status inputs plus the admitted project set.
pub(super) fn status_for_projects(
    registry: &Db,
    metadata: &Db,
    selected: &[Project],
    stats: &Stats,
    watchers: u64,
    restart_notice: Option<&str>,
    watching: &dyn Fn(i64) -> bool,
    coverage: &dyn Fn(&Project) -> Option<Coverage>,
    dense: Option<&DenseCache>,
) -> Result<Value> {
    let mut projects = Vec::new();
    for project in selected {
        let mut entry = project_entry(
            registry,
            metadata,
            project,
            Some(watching(project.id)),
            true,
        )?;
        entry["root_state"] = json!(registry::root_state(&project.canonical_root).as_str());
        entry["index_generation"] =
            json!(repo::index_generation(metadata.connection(), project.id)?);
        let hybrid_on = coverage(project).is_some();
        entry["embed_coverage"] = match coverage(project) {
            Some(cov) => json!({ "cached": cov.cached, "total": cov.total }),
            None => Value::Null,
        };
        entry["ann"] = ann_state(dense, project.id, hybrid_on);
        projects.push(entry);
    }
    status_document(registry, &projects, stats, watchers, restart_notice, dense)
}

pub(super) fn status_document(
    registry: &Db,
    projects: &[Value],
    stats: &Stats,
    watchers: u64,
    restart_notice: Option<&str>,
    dense: Option<&DenseCache>,
) -> Result<Value> {
    let hint = projects
        .is_empty()
        .then_some("run `docsbase index` in your project");
    Ok(json!({
        "protocol_version": PROTOCOL_VERSION,
        "build_id": build_id(),
        "schema_version": registry.schema_version()?,
        "projects": projects,
        "query_cache": query_cache_json(dense),
        "sessions": stats.sessions,
        "fd_count": stats.fd_count,
        "threads": stats.threads,
        "watchers": watchers,
        "hint": hint,
        "restart_required": restart_notice.is_some(),
        "notice": restart_notice,
    }))
}

fn project_entry(
    registry: &Db,
    metadata: &Db,
    project: &Project,
    watched: Option<bool>,
    with_git: bool,
) -> Result<Value> {
    let counts = repo::project_counts(metadata.connection(), project.id)?;
    project_entry_with_counts(registry, project, counts, watched, with_git)
}

pub(super) fn project_entry_with_counts(
    registry: &Db,
    project: &Project,
    counts: repo::ProjectCounts,
    watched: Option<bool>,
    with_git: bool,
) -> Result<Value> {
    // The newest job's own warnings and error are surfaced whatever its state:
    // a dropped watcher batch records its lost paths here (FR-19), while a
    // failed full job carries `error` and no warnings. An older job's warnings
    // never leak through a newer row (FR-26).
    let (warnings, last_error) = match repo::latest_job(registry.connection(), project.id)? {
        Some((_state, Some(raw))) => {
            let stats = serde_json::from_str::<Value>(&raw).unwrap_or(Value::Null);
            (
                stats
                    .get("warnings")
                    .cloned()
                    .unwrap_or_else(|| Value::Array(Vec::new())),
                stats.get("error").cloned(),
            )
        }
        _ => (Value::Array(Vec::new()), None),
    };
    let mut entry = json!({
        "id": project.id,
        "name": project.name,
        "root": project.canonical_root,
        "status": project.status.as_str(),
        "docs": counts.docs,
        "chunks": counts.chunks,
        "last_indexed_at": project.last_indexed_at,
        "warnings": warnings,
    });
    if let Some(error) = last_error {
        entry["last_error"] = error;
    }
    if let Some(watched) = watched {
        entry["watched"] = json!(watched);
    }
    if with_git && let Some(git) = crate::vcs::state(&project.canonical_root) {
        entry["git"] = json!({
            "branch": git.branch,
            "head": git.head,
            "detached": git.detached,
            "is_worktree": git.is_worktree,
        });
    }
    Ok(entry)
}

/// Creates a `queued` sync job for `project`; when an active job already
/// exists, returns its id with `false` (FR-17).
///
/// # Errors
/// Returns [`Error::Internal`] on `SQLite` failures.
pub fn enqueue_sync(db: &Db, project: &Project) -> Result<(i64, bool)> {
    enqueue_sync_with_retention(db, project, repo::MAX_SYNC_JOBS)
}

pub(crate) fn enqueue_sync_with_retention(
    db: &Db,
    project: &Project,
    max_sync_jobs: usize,
) -> Result<(i64, bool)> {
    for _ in 0..3 {
        if let Some(id) = repo::create_sync_job(db.connection(), project.id)? {
            // Best effort: a prune failure must not strand a queued job with
            // no runner blocking later syncs (FR-17).
            if let Err(err) = repo::prune_sync_jobs_to(db.connection(), project.id, max_sync_jobs) {
                eprintln!("warning: cannot prune sync jobs: {err}");
            }
            return Ok((id, true));
        }
        // The blocking insert lost to an active job; it may finish before the
        // select (its runner uses another connection), so retry the pair.
        if let Some(active) = repo::active_sync_job(db.connection(), project.id)? {
            return Ok((active.id, false));
        }
    }
    Err(Error::internal(format!(
        "sync jobs for project {} are racing repeatedly",
        project.id
    )))
}

/// Runs a queued job to completion on its own database connection (daemon
/// background task, FR-17); job state survives restarts.
/// Compatibility adapter; runtime uses [`execute_sync_job_with_vectors`].
///
/// Setup failures (missing project, unreadable config) also record `error`,
/// so the project never keeps a stuck `queued` job that would block FR-17
/// syncs; only an unopenable registry leaves the row untouched.
///
/// # Errors
/// Propagates setup and indexing errors after persisting them.
pub fn execute_sync_job(
    cache: &Path,
    job_id: i64,
    project_id: i64,
    config: &Config,
) -> Result<Project> {
    execute_sync_job_with_settings(
        cache,
        job_id,
        project_id,
        config,
        &crate::store::settings::standalone()?,
    )
}

/// Runs a background job with the owning daemon's resolved storage policy.
///
/// # Errors
/// Returns the setup/indexing errors described by [`execute_sync_job`].
pub fn execute_sync_job_with_settings(
    cache: &Path,
    job_id: i64,
    project_id: i64,
    config: &Config,
    settings: &crate::config::schema::Resolved<crate::store::settings::DbSettings>,
) -> Result<Project> {
    execute_sync_job_with_dense_policy(
        cache,
        job_id,
        project_id,
        config,
        settings,
        &crate::hybrid::dense::DenseCacheLimits::default(),
    )
}

/// Execute a sync with the owning daemon's storage and immutable dense policy.
///
/// # Errors
/// Same setup/indexing failures as [`execute_sync_job_with_settings`].
pub fn execute_sync_job_with_dense_policy(
    cache: &Path,
    job_id: i64,
    project_id: i64,
    config: &Config,
    settings: &crate::config::schema::Resolved<crate::store::settings::DbSettings>,
    dense: &crate::hybrid::dense::DenseCacheLimits,
) -> Result<Project> {
    execute_sync_job_using(cache, job_id, project_id, settings, |db, project| {
        run_sync_job_in_with_dense_policy(db, cache, job_id, project, config, dense)
    })
}

/// Execute a sync with one prepared config, provider and vector-source snapshot.
/// The source is admitted before opening the child registry connection.
///
/// # Errors
/// Root admission and the setup/indexing failures of [`execute_sync_job`].
#[allow(clippy::too_many_arguments)] // Explicit snapshots and component policies.
pub fn execute_sync_job_with_vectors(
    cache: &Path,
    job_id: i64,
    project_id: i64,
    config: &Config,
    settings: &crate::config::schema::Resolved<crate::store::settings::DbSettings>,
    dense: &crate::hybrid::dense::DenseCacheLimits,
    stages: &HybridStages,
    source: &crate::vector_cache::VectorCacheSource,
) -> Result<Project> {
    source.validate_root(cache)?;
    execute_sync_job_using(cache, job_id, project_id, settings, |db, project| {
        run_sync_job_in_with_vectors(db, cache, job_id, project, config, dense, stages, source)
    })
}

fn execute_sync_job_using(
    cache: &Path,
    job_id: i64,
    project_id: i64,
    settings: &crate::config::schema::Resolved<crate::store::settings::DbSettings>,
    run: impl FnOnce(&mut Db, &Project) -> Result<JobStats>,
) -> Result<Project> {
    let mut db = Db::open_with_settings(cache, settings)?;
    let setup = (|| -> Result<Project> {
        registry::project_by_id(&db, project_id)?.ok_or_else(|| Error::Project {
            message: format!("project {project_id} disappeared from the registry"),
            instruction: None,
        })
    })();
    let outcome = match setup {
        Ok(project) => run(&mut db, &project),
        Err(err) => {
            let stats = json!({ "error": err.to_string() }).to_string();
            if let Err(record) =
                repo::finish_sync_job(db.connection(), job_id, SyncState::Error, Some(&stats))
            {
                eprintln!("warning: cannot record sync job {job_id} failure: {record}");
            }
            Err(err)
        }
    };
    let final_project =
        registry::project_by_id(&db, project_id)?.ok_or_else(|| Error::Project {
            message: format!("project {project_id} disappeared after job {job_id}"),
            instruction: None,
        })?;
    outcome.map(|_| final_project)
}

/// Marks `job_id` running, runs the full index and records the terminal
/// state with statistics (FR-17).
///
/// # Errors
/// Propagates indexing errors after persisting them in `sync_jobs`.
pub fn run_sync_job_in(
    db: &mut Db,
    cache: &Path,
    job_id: i64,
    project: &Project,
    config: &Config,
) -> Result<JobStats> {
    run_sync_job_in_with_dense_policy(
        db,
        cache,
        job_id,
        project,
        config,
        &crate::hybrid::dense::DenseCacheLimits::default(),
    )
}

/// Run a sync using the runtime's dense policy for ANN backfill pins.
///
/// # Errors
/// Same indexing/persistence failures as [`run_sync_job_in`].
pub fn run_sync_job_in_with_dense_policy(
    db: &mut Db,
    cache: &Path,
    job_id: i64,
    project: &Project,
    config: &Config,
    dense: &crate::hybrid::dense::DenseCacheLimits,
) -> Result<JobStats> {
    run_sync_job_using(db, job_id, |db| {
        // After the index pass, a full embedding sweep over every project chunk
        // completes the coverage a previous offline period left behind (FR-15);
        // cached chunks cost nothing, so this is a no-op once covered.
        run_project_index_using(
            db,
            cache,
            project,
            Some(job_id),
            config.index_writer,
            |db, index| run_full(db, index, project, config),
        )
        .and_then(|stats| {
            hybrid_jobs::embed_project_chunks_with_policy(
                db,
                &config.hybrid_cfg,
                &config.providers,
                project.id,
                dense,
            )?;
            Ok(stats)
        })
    })
}

/// Sync through prepared stages, carrying the source into indexing and backfill.
/// Config supplies indexing limits; the supplied stages select embedding.
///
/// # Errors
/// Root admission before state changes, or persisted indexing/provider failures.
#[allow(clippy::too_many_arguments)] // Explicit snapshots and component policies.
pub fn run_sync_job_in_with_vectors(
    db: &mut Db,
    cache: &Path,
    job_id: i64,
    project: &Project,
    config: &Config,
    dense: &crate::hybrid::dense::DenseCacheLimits,
    stages: &HybridStages,
    source: &crate::vector_cache::VectorCacheSource,
) -> Result<JobStats> {
    source.validate_root(cache)?;
    source.validate_root(db.cache_root())?;
    run_sync_job_using(db, job_id, |db| {
        let embedding = crate::index::job::IndexEmbedding::new(source, stages.embedder.as_deref());
        let stats = run_project_index_using(
            db,
            cache,
            project,
            Some(job_id),
            config.index_writer,
            |db, index| {
                crate::index::job::run_full_with_embedding(db, index, project, config, &embedding)
            },
        )?;
        if let Some(embedder) = &stages.embedder {
            hybrid_jobs::embed_project_chunks_from(
                db,
                embedder.as_ref(),
                project.id,
                stages.ranking == Ranking::Rrf,
                dense,
                source,
            )?;
        }
        Ok(stats)
    })
}

fn run_sync_job_using(
    db: &mut Db,
    job_id: i64,
    run: impl FnOnce(&mut Db) -> Result<JobStats>,
) -> Result<JobStats> {
    repo::mark_sync_running(db.connection(), job_id)?;
    let mut outcome = run(db);
    // This is the exact record captured before the lexical lease ended. Never
    // sample the project's current generation/outcome here: another direct
    // writer may already have completed before terminal/backfill persistence.
    let mut record = retained_sync_record(db, job_id)?;
    if let Ok(stats) = &outcome {
        let valid = serde_json::from_value::<JobStats>(record.clone())
            .ok()
            .as_ref()
            == Some(stats)
            && record
                .get("index_outcome")
                .cloned()
                .and_then(|identity| {
                    serde_json::from_value::<super::readiness::SyncAttribution>(identity).ok()
                })
                .is_some_and(|identity| identity.valid());
        if !valid {
            outcome = Err(Error::internal("sync lexical attribution is unavailable"));
        }
    }
    let state = match &outcome {
        Ok(_) => SyncState::Done,
        Err(err) => {
            record["error"] = json!(err.to_string());
            SyncState::Error
        }
    };
    let stats_json = serde_json::to_string(&record)
        .map_err(|err| Error::internal_with_source("serialize terminal sync result", err))?;
    repo::finish_sync_job(db.connection(), job_id, state, Some(&stats_json))?;
    outcome
}

// The association envelope is bounded by the existing state-record boundary.
pub(crate) fn retained_sync_record(db: &Db, job_id: i64) -> Result<Value> {
    let bound = i64::try_from(crate::limits::MAX_STATE_BYTES)
        .map_err(|_| Error::internal("sync record bound overflow"))?;
    let raw: Option<Vec<u8>> = db
        .connection()
        .query_row(
            "SELECT CASE WHEN typeof(stats_json)='text' AND length(CAST(stats_json AS BLOB))<=?2
            THEN CAST(stats_json AS BLOB) END FROM sync_jobs WHERE id=?1",
            rusqlite::params![job_id, bound],
            |row| row.get(0),
        )
        .map_err(crate::store::repo::db_error)?;
    Ok(raw
        .and_then(|raw| serde_json::from_slice::<Value>(&raw).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({})))
}

pub(crate) fn associate_sync_index(
    db: &Db,
    job_id: i64,
    project_id: i64,
    stats: &JobStats,
) -> Result<()> {
    let outcome = crate::index::outcome::read(db, project_id)?
        .ok_or_else(|| Error::internal("completed sync has no current lexical outcome"))?;
    if outcome.stats != *stats {
        return Err(Error::internal(
            "sync counters differ from its lexical outcome",
        ));
    }
    let mut record = serde_json::to_value(stats)
        .map_err(|err| Error::internal_with_source("serialize sync counters", err))?;
    record["index_outcome"] =
        serde_json::to_value(super::readiness::SyncAttribution::from(&outcome))
            .map_err(|err| Error::internal_with_source("serialize sync attribution", err))?;
    let raw = serde_json::to_string(&record)
        .map_err(|err| Error::internal_with_source("serialize sync record", err))?;
    if u64::try_from(raw.len()).map_or(true, |length| length > crate::limits::MAX_STATE_BYTES) {
        return Err(Error::internal(
            "sync attribution exceeds state-record bound",
        ));
    }
    let changed = db
        .connection()
        .execute(
            "UPDATE sync_jobs SET stats_json=?1 WHERE id=?2 AND project_id=?3 AND state='running'",
            rusqlite::params![raw, job_id, project_id],
        )
        .map_err(crate::store::repo::db_error)?;
    if changed != 1 {
        return Err(Error::internal("sync attribution job is not running"));
    }
    Ok(())
}

/// `sync_status(job_id)`: persistent job state and statistics (FR-17).
///
/// # Errors
/// Returns [`Error::Protocol`] when `job_id` is missing and
/// [`Error::Project`] for an unknown id.
pub fn sync_status(db: &Db, args: &Value) -> Result<Value> {
    let job_id = match args.get("job_id") {
        Some(value) => value.as_i64().ok_or_else(|| Error::Protocol {
            message: format!("sync_status: job_id must be an integer, got {value}"),
        })?,
        None => {
            return Err(Error::Protocol {
                message: "sync_status: missing job_id".to_owned(),
            });
        }
    };
    let job = repo::sync_job(db.connection(), job_id)?.ok_or_else(|| Error::Project {
        message: format!("unknown sync job id {job_id}"),
        instruction: None,
    })?;
    Ok(sync_job_value(&job))
}

/// JSON view of a sync job row.
#[must_use]
pub fn sync_job_value(job: &SyncJob) -> Value {
    json!({
        "job_id": job.id,
        "project_id": job.project_id,
        "state": job.state.as_str(),
        "started_at": job.started_at,
        "finished_at": job.finished_at,
        "stats": job
            .stats_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok()),
    })
}

/// Registers (by the caller) and indexes `project` under the per-project
/// writer lease, updating statuses (FR-11, I5).
///
/// # Errors
/// Propagates indexing and status errors.
pub fn run_project_index(
    db: &mut Db,
    cache: &Path,
    project: &Project,
    config: &Config,
) -> Result<JobStats> {
    run_project_index_using(
        db,
        cache,
        project,
        None,
        config.index_writer,
        |db, index| run_full(db, index, project, config),
    )
}

/// Index with the composition root's prepared provider and vector owner.
/// Both cache paths are admitted before project status or index files change.
///
/// # Errors
/// Root admission, writer-lease, indexing and status errors.
pub fn run_project_index_with_vectors(
    db: &mut Db,
    cache: &Path,
    project: &Project,
    config: &Config,
    stages: &HybridStages,
    source: &crate::vector_cache::VectorCacheSource,
) -> Result<JobStats> {
    source.validate_root(cache)?;
    source.validate_root(db.cache_root())?;
    let embedding = crate::index::job::IndexEmbedding::new(source, stages.embedder.as_deref());
    run_project_index_using(
        db,
        cache,
        project,
        None,
        config.index_writer,
        |db, index| {
            crate::index::job::run_full_with_embedding(db, index, project, config, &embedding)
        },
    )
}

fn run_project_index_using(
    db: &mut Db,
    cache: &Path,
    project: &Project,
    sync_job_id: Option<i64>,
    writer_settings: crate::index::writer_settings::IndexWriterSettings,
    run: impl FnOnce(&mut Db, &mut crate::index::tantivy_index::IndexHandle) -> Result<JobStats>,
) -> Result<JobStats> {
    lifecycle::with_writer_lease(cache, project.id, || {
        registry::set_status(db, project.id, ProjectStatus::Indexing)?;
        let outcome = (|| -> Result<JobStats> {
            let mut index = crate::index::tantivy_index::IndexHandle::open_or_create_with_settings(
                &lifecycle::index_dir(cache, project.id),
                writer_settings,
            )?;
            run(db, &mut index)
        })();
        match outcome {
            Ok(stats) => {
                if let Some(job_id) = sync_job_id {
                    associate_sync_index(db, job_id, project.id, &stats)?;
                }
                Ok(stats)
            }
            Err(err) => {
                if let Err(status_err) = registry::set_status(db, project.id, ProjectStatus::Error)
                {
                    eprintln!(
                        "warning: cannot mark project {} as error: {status_err}",
                        project.id
                    );
                }
                Err(err)
            }
        }
    })
}

fn ensure_indexed(project: &Project) -> Result<()> {
    if project.status != ProjectStatus::Indexed {
        return Err(Error::Project {
            message: format!(
                "project '{}' is not indexed (status: {})",
                project.name,
                project.status.as_str()
            ),
            instruction: Some("run `docsbase index`".to_owned()),
        });
    }
    if project.schema_version != migrations::PROJECT_SCHEMA_VERSION {
        return Err(Error::Project {
            message: format!(
                "project '{}' indexes use schema {} while this build expects {}",
                project.name,
                project.schema_version,
                migrations::PROJECT_SCHEMA_VERSION
            ),
            instruction: Some("run `docsbase index` to rebuild".to_owned()),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tempfile::TempDir;

    use crate::hybrid::Reranker;
    use crate::index::job::run_full;
    use crate::index::tantivy_index::IndexHandle;
    use crate::store::models::ProjectStatus;
    use crate::vector_cache::Embedder;

    /// Reranker that reverses the candidates, scores by rank and records the
    /// documents it saw (FR-11 contract; SC-2).
    #[derive(Default)]
    struct ReverseReranker {
        calls: AtomicUsize,
        top_ns: std::sync::Mutex<Vec<usize>>,
        documents: std::sync::Mutex<Vec<String>>,
    }

    impl Reranker for ReverseReranker {
        #[allow(clippy::cast_precision_loss)]
        fn rerank(&self, _query: &str, docs: &[String], top_n: usize) -> Result<Vec<(usize, f32)>> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.top_ns.lock().expect("top_ns").push(top_n);
            self.documents
                .lock()
                .expect("documents")
                .extend(docs.iter().cloned());
            let n = docs.len().min(top_n);
            Ok((0..n)
                .map(|rank| (docs.len() - 1 - rank, (n - rank) as f32))
                .collect())
        }
    }

    const DOCS: &[(&str, &str)] = &[
        ("a.md", "# A\n\nwidgets alpha text about gizmos.\n"),
        ("b.md", "# B\n\nwidgets beta text about sprockets.\n"),
        ("c.md", "# C\n\nwidgets gamma text about cogs.\n"),
    ];

    fn env() -> (TempDir, Db, crate::store::models::Project) {
        env_with_docs(DOCS)
    }

    fn env_with_docs(docs: &[(&str, &str)]) -> (TempDir, Db, crate::store::models::Project) {
        let cache = TempDir::new().expect("cache");
        let root = TempDir::new().expect("root");
        for (rel, body) in docs {
            fs::write(root.path().join(rel), body).expect("write doc");
        }
        let mut db = Db::open(cache.path()).expect("db");
        let canonical_root = root.path().canonicalize().expect("canonical root");
        let mut project = registry::ensure_project(&mut db, &canonical_root).expect("project");
        let mut index =
            IndexHandle::open_or_create(&lifecycle::index_dir(cache.path(), project.id))
                .expect("index");
        run_full(&mut db, &mut index, &project, &Config::default()).expect("index run");
        // Persist the same indexed state that production binding reads.
        registry::mark_indexed(&db, project.id).expect("persist indexed status");
        project.status = ProjectStatus::Indexed;
        (cache, db, project)
    }

    #[test]
    fn ann_recovery_respects_the_beam_and_reports_exact_fallback() {
        use crate::hybrid::ann::AnnIndex;
        use crate::hybrid::ann_settings::{AnnBuildSettings, AnnSearchSettings};

        // Fixed multiplicative sequence. With a narrow beam the third
        // upper-layer point beats HNSW's top hit. The true winner is different.
        let vector = |i: u32| -> Vec<f32> {
            (1..=32)
                .map(|j| {
                    let bits = ((i + 1) * j).wrapping_mul(2_654_435_769);
                    f32::from(u16::try_from(bits >> 16).unwrap()) - 32_768.0
                })
                .collect()
        };
        let rows: Vec<_> = (0..512)
            .map(|i| (u64::from(i), Arc::from(vector(i))))
            .collect();
        let graph = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .unwrap()
            .install(|| {
                AnnIndex::build_with_settings(&rows, 32, AnnBuildSettings::new(8, 16).unwrap())
                    .unwrap()
            });
        let query = vector(811);
        let exact = dense::top_k(&query, &rows, 1).unwrap();
        assert_eq!(exact[0].0, 201);
        let (cache, db, project) = env();
        let policy = crate::search::settings::standalone().unwrap();
        let budget = PayloadBudget::new(policy.settings().clone()).unwrap();
        let context = SearchContext {
            stages: &HybridStages::default(),
            dense: &DenseCache::new(),
            cache: cache.path(),
            project: &project,
            window: 1,
            ann_search: Some(AnnSearchSettings::new(3, 3, 1).unwrap()),
            payload_budget: &budget,
            operation: SearchOperation::new(
                policy.settings(),
                std::time::Instant::now(),
                Cancellation::new(),
            )
            .unwrap(),
        };
        let request = DenseQuery {
            text: "test",
            index: ProjectIndex::legacy(project.id, 1).unwrap(),
            fetch: 1,
            vector: Some(&query),
        };
        let mut degraded = Vec::new();
        let state = std::cell::Cell::new(None);
        let hits = search_graph(
            &context,
            MetadataSource::Borrowed(&db),
            request,
            ("test/model", &query),
            &graph,
            &mut degraded,
            |s, _| state.set(Some(s)),
        )
        .unwrap();
        assert_eq!(hits, exact);
        assert_eq!(state.get(), Some(AnnState::Fallback));
        assert_eq!(degraded, vec![Degraded::ExactFallback]);

        let small = AnnSearchSettings::new(2, 2, 1).unwrap();
        let interrupted = || Err(Error::internal("cancelled recovery"));
        assert!(matches!(
            graph.search_checked(&rows[0].1, 1, None, interrupted),
            Ok(AnnSearch::Approximate(_))
        ));
        assert!(matches!(
            graph.search_checked(&query, 1, Some(&small), interrupted),
            Ok(AnnSearch::Approximate(_))
        ));
        assert!(
            graph
                .search_checked(&query, 1, context.ann_search.as_ref(), interrupted)
                .unwrap_err()
                .to_string()
                .contains("cancelled recovery")
        );
    }

    fn chunk_ids(value: &Value) -> Vec<u64> {
        value
            .as_array()
            .expect("array")
            .iter()
            .map(|row| row["chunk_id"].as_u64().expect("chunk_id"))
            .collect()
    }

    /// Spy embedder: records whether `embed_query`/`embed` were called and
    /// returns fixed vectors (FR-10, SC-9).
    #[derive(Default)]
    struct SpyEmbedder {
        query_calls: AtomicUsize,
        passage_calls: AtomicUsize,
    }

    impl Embedder for SpyEmbedder {
        fn model_id(&self) -> &'static str {
            "spy/model@d3@l2"
        }

        #[allow(clippy::cast_precision_loss)]
        fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
            self.passage_calls.fetch_add(1, Ordering::SeqCst);
            Ok(texts
                .iter()
                .map(|text| vec![text.len() as f32, 0.0, 0.0])
                .collect())
        }

        #[allow(clippy::cast_precision_loss)]
        fn embed_query(&self, text: &str) -> Result<Vec<f32>> {
            self.query_calls.fetch_add(1, Ordering::SeqCst);
            Ok(vec![text.len() as f32, 0.0, 0.0])
        }
    }

    #[test]
    fn search_rejects_an_invalid_persisted_content_revision() {
        let (cache, db, project) = env();
        let args = json!({"query":"widgets","limit":1});
        let revision = repo::index_generation(db.connection(), project.id).unwrap();
        assert!(search_docs(&db, cache.path(), &project, &args).is_ok());
        db.connection()
            .execute(
                "UPDATE projects SET index_generation = -1 WHERE id = ?1",
                [project.id],
            )
            .unwrap();
        let pool = crate::store::read_pool::ReadPool::prepare(
            cache.path(),
            db.settings(),
            &crate::store::settings::standalone_read_pool().unwrap(),
        )
        .unwrap();
        let config = Config::default();
        let readiness = crate::daemon::readiness::observe(&pool, &project, &config, None);
        assert!(
            matches!(readiness, Err(Error::Project { message, .. }) if message.contains("invalid index generation"))
        );
        let result = search_docs(&db, cache.path(), &project, &args);
        assert!(
            matches!(result, Err(Error::Project { message, .. }) if message.contains("invalid index generation"))
        );
        assert_eq!(
            repo::index_generation(db.connection(), project.id).unwrap(),
            -1
        );
        db.connection()
            .execute(
                "UPDATE projects SET index_generation = ?1 WHERE id = ?2",
                [revision, project.id],
            )
            .unwrap();
        let restored = search_docs(&db, cache.path(), &project, &args).unwrap();
        assert_eq!(restored.as_array().unwrap().len(), 1);
    }

    #[test]
    fn dense_search_path_uses_embed_query() {
        let (_cache, db, project) = env();
        let spy = Arc::new(SpyEmbedder::default());
        let stages = HybridStages {
            embedder: Some(spy.clone()),
            reranker: None,
            ranking: Ranking::Rrf,
        };
        let dense = DenseCache::new();
        let mut degraded = Vec::new();
        let policy = crate::search::settings::standalone().expect("search policy");
        let budget = PayloadBudget::new(policy.settings().clone()).expect("budget");
        let context = SearchContext {
            stages: &stages,
            dense: &dense,
            cache: db.cache_root(),
            project: &project,
            window: 10,
            ann_search: None,
            payload_budget: &budget,
            operation: SearchOperation::new(
                policy.settings(),
                std::time::Instant::now(),
                Cancellation::new(),
            )
            .expect("operation"),
        };
        let hits = dense_candidates(
            &context,
            MetadataSource::Borrowed(&db),
            &|| Ok(()),
            DenseQuery {
                text: "widgets",
                vector: None,
                index: snapshot_info(&db, &project, None).expect("index binding"),
                fetch: 10,
            },
            &mut degraded,
        )
        .expect("dense candidates");
        // The query path must go through `embed_query` (registry prefixes),
        // never through the passage `embed`.
        assert_eq!(spy.query_calls.load(Ordering::SeqCst), 1);
        assert_eq!(spy.passage_calls.load(Ordering::SeqCst), 0);
        // With an empty cache and exact-only dense, no hits are expected but
        // the call must succeed.
        assert!(hits.len() <= 10);
    }

    struct BetaEmbedder;

    impl Embedder for BetaEmbedder {
        fn model_id(&self) -> &'static str {
            "test/fusion@d2@l2"
        }

        fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
            Ok(texts
                .iter()
                .map(|text| {
                    if text.contains("beta") {
                        vec![1.0, 0.0]
                    } else if text.contains("gamma") {
                        vec![0.6, 0.8]
                    } else {
                        vec![0.0, 1.0]
                    }
                })
                .collect())
        }

        fn embed_query(&self, _text: &str) -> Result<Vec<f32>> {
            Ok(vec![1.0, 0.0])
        }
    }

    #[test]
    fn v2_fusion_weights_change_rank_and_reach_refill() {
        let gamma_paragraph = format!("gamma gamma {}\n\n", "x".repeat(1000));
        let gamma = format!("# Gamma\n\n{}", gamma_paragraph.repeat(4));
        let (cache, db, project) =
            env_with_docs(&[("a.md", "unrelated"), ("b.md", "beta"), ("c.md", &gamma)]);
        crate::hybrid::jobs::embed_project_chunks_with(&db, &BetaEmbedder, project.id).unwrap();
        let stages = HybridStages {
            embedder: Some(Arc::new(BetaEmbedder)),
            reranker: None,
            ranking: Ranking::Rrf,
        };
        let dense = DenseCache::new();
        let policy = crate::search::settings::standalone().unwrap();
        let budget = PayloadBudget::new(policy.settings().clone()).unwrap();
        let config_dir = tempfile::tempdir().unwrap();
        let config_file = config_dir.path().join("config.toml");

        let search = |rrf_table: &str, args: &Value| {
            fs::write(&config_file, format!("config_version = 2\n{rrf_table}")).unwrap();
            let config = Config::load_from(config_dir.path(), None).unwrap();
            search_docs_with_ranking_settings(
                &SearchContext {
                    stages: &stages,
                    dense: &dense,
                    cache: cache.path(),
                    project: &project,
                    window: 2,
                    ann_search: None,
                    payload_budget: &budget,
                    operation: SearchOperation::new(
                        policy.settings(),
                        std::time::Instant::now(),
                        Cancellation::new(),
                    )
                    .unwrap(),
                },
                MetadataSource::Borrowed(&db),
                args,
                || Ok(()),
                SearchRankingSettings::from(&config),
            )
            .unwrap()
        };

        let plain = json!({"query": "gamma", "limit": 2, "explain": true});
        let before = search("", &plain);
        assert_eq!(before["hits"][0]["path"], "c.md");
        let after = search(
            "[rrf]\nrank_constant = 1\nlexical_weight = 0.25\ndense_weight = 4.0\n",
            &plain,
        );
        assert_eq!(after["hits"][0]["path"], "b.md");
        assert_eq!(after["hits"][0]["score"], 2.0);
        assert_eq!(
            after["meta"]["index_generation"],
            before["meta"]["index_generation"]
        );

        let dedupe = json!({
            "query": "gamma", "limit": 2, "explain": true, "dedupe": "path", "n_per_doc": 1
        });
        let refilled = search(
            "[rrf]\nrank_constant = 1\nlexical_weight = 4.0\ndense_weight = 0.25\n",
            &dedupe,
        );
        assert!(
            refilled["meta"]["refill"]["rounds"].as_u64().unwrap() > 1,
            "{refilled}"
        );
        assert_eq!(refilled["hits"][0]["path"], "c.md");
        assert!(refilled["hits"][0]["score"].as_f64().unwrap() >= 2.0);
        assert_eq!(refilled["hits"][1]["path"], "b.md");
        assert_eq!(refilled["hits"][1]["score"], 0.125);
        assert_eq!(
            refilled["meta"]["index_generation"],
            before["meta"]["index_generation"]
        );
    }

    #[test]
    fn rerank_reorders_hits_and_replaces_scores() {
        let (cache, db, project) = env();
        let args = json!({ "query": "widgets", "limit": 3 });

        let bm25 = search_docs_with(
            &HybridStages::default(),
            &DenseCache::new(),
            &db,
            cache.path(),
            &project,
            &args,
            DEFAULT_RERANK_WINDOW,
        )
        .expect("bm25 search");
        let bm25_ids = chunk_ids(&bm25);
        assert_eq!(bm25_ids.len(), 3);

        let reranker = Arc::new(ReverseReranker::default());
        let stages = HybridStages {
            embedder: None,
            reranker: Some(reranker.clone()),
            ranking: Ranking::Lexical,
        };
        let result = search_docs_with(
            &stages,
            &DenseCache::new(),
            &db,
            cache.path(),
            &project,
            &args,
            50,
        )
        .expect("reranked search");
        let result_ids = chunk_ids(&result);
        let mut expected = bm25_ids.clone();
        expected.reverse();
        assert_eq!(result_ids, expected, "provider order replaces BM25 order");
        assert_eq!(reranker.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            reranker.documents.lock().expect("documents").len(),
            3,
            "every candidate is sent once; window clamps to the hit count"
        );

        let scores: Vec<f64> = result
            .as_array()
            .expect("array")
            .iter()
            .map(|row| row["score"].as_f64().expect("score"))
            .collect();
        assert_eq!(scores, vec![3.0, 2.0, 1.0], "score = relevance_score");
        for row in result.as_array().expect("array") {
            assert!(row["path"].is_string(), "citations survive the rerank");
        }
    }

    #[test]
    fn rerank_false_keeps_bm25_order_and_skips_the_provider() {
        let (cache, db, project) = env();
        let bm25 = search_docs_with(
            &HybridStages::default(),
            &DenseCache::new(),
            &db,
            cache.path(),
            &project,
            &json!({ "query": "widgets", "limit": 3 }),
            DEFAULT_RERANK_WINDOW,
        )
        .expect("bm25 search");

        let reranker = Arc::new(ReverseReranker::default());
        let stages = HybridStages {
            embedder: None,
            reranker: Some(reranker.clone()),
            ranking: Ranking::Lexical,
        };
        let value = search_docs_with(
            &stages,
            &DenseCache::new(),
            &db,
            cache.path(),
            &project,
            &json!({ "query": "widgets", "limit": 3, "rerank": false }),
            50,
        )
        .expect("strict bm25");
        assert_eq!(chunk_ids(&value), chunk_ids(&bm25));
        assert_eq!(reranker.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn rerank_ranks_the_whole_fetch_window_even_above_the_config_window() {
        let (cache, db, project) = env();
        let reranker = Arc::new(ReverseReranker::default());
        let stages = HybridStages {
            embedder: None,
            reranker: Some(reranker.clone()),
            ranking: Ranking::Lexical,
        };
        let value = search_docs_with(
            &stages,
            &DenseCache::new(),
            &db,
            cache.path(),
            &project,
            &json!({ "query": "widgets", "limit": 3 }),
            2,
        )
        .expect("limit above the config window");
        assert_eq!(value.as_array().expect("array").len(), 3);
        assert_eq!(
            *reranker.top_ns.lock().expect("top_ns"),
            vec![3],
            "top_n = fetch = max(limit, window)"
        );
    }

    #[test]
    fn rerank_true_without_a_stage_is_a_protocol_error() {
        let (cache, db, project) = env();
        let error = search_docs_with(
            &HybridStages::default(),
            &DenseCache::new(),
            &db,
            cache.path(),
            &project,
            &json!({ "query": "widgets", "rerank": true }),
            DEFAULT_RERANK_WINDOW,
        )
        .expect_err("explicit rerank without a stage must fail");
        assert!(
            matches!(&error, Error::Protocol { message } if message.contains("rerank")),
            "{error}"
        );
    }
}

#[cfg(test)]
#[path = "sync_readiness_tests.rs"]
mod sync_readiness_tests;
