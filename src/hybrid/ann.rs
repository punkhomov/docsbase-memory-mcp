//! HNSW wrapper for the dense channel (spec ann-index T3): build, search and
//! safe load of a persisted index (`hnsw_rs 0.3.5` + `ouroboros 0.18.5`).
//!
//! The wrapper is the seam that keeps ANN panic/error handling inside this
//! module: the underlying crate panics on malformed dumps, and every entry
//! point converts those into [`Error::Internal`] so callers fall back to
//! exact search (FR-5).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::Arc;

use hnsw_rs::prelude::*;

use crate::error::{Error, Result};
use crate::hybrid::ann_settings::{AnnBuildSettings, AnnSearchSettings, PERSISTED_LAYERS};
use crate::hybrid::ann_store::{AnnArtifact, AnnKey, AnnSlot, AnnSlotPin, AnnStore};

// FR-5/SC-4 convert `hnsw_rs` panics into `Error::Internal` through
// `catch_unwind`, which only works while unwinding is enabled. With
// `panic = "abort"` every such panic would abort the process instead of
// falling back to exact search, and the regression would be invisible in
// dev/test builds. Reject the profile at compile time instead.
const _: () = assert!(
    cfg!(panic = "unwind"),
    "panic = \"abort\" removes the ANN-to-exact fallback (FR-5/SC-4)"
);

/// Projects below this vector count always use exact `top_k` (OQ-3,
/// provisional; calibrated in T6).
pub const ANN_MIN_VECTORS: usize = super::dense_settings::DEFAULT_ANN_MIN_VECTORS;

/// Indexes at or below this size are built sequentially: the parallel insert
/// is racy on tiny graphs (two points can lose a neighbour) and provides no
/// benefit at this scale.
const SEQUENTIAL_BUILD_MAX: usize = 64;

// Allowance for the in-process graph over its vector payload. The CF8 probe
// measured ~4.5 kB/point including the payload after a 20k×96 reload.
// The estimate also charges the vector bytes for mmap's potentially warm pages.
const GRAPH_OVERHEAD_BYTES: usize = 4608;

/// Compatibility beam; `hnsw_rs` may promote it above the cap for large fetch.
fn ef_for(fetch: usize) -> usize {
    AnnSearchSettings::owner_defaults().legacy_beam_for(fetch)
}

/// Owning wrapper for a persisted index (spike T1): `HnswIo` owns the mmap
/// or heap storage and `Hnsw` borrows it, so `HnswIo` must outlive `Hnsw`.
#[ouroboros::self_referencing]
struct LoadedAnn {
    io: HnswIo,
    #[borrows(mut io)]
    #[not_covariant]
    index: Hnsw<'this, f32, DistCosine>,
}

enum Kind {
    /// Freshly built, not yet persisted.
    Built(Hnsw<'static, f32, DistCosine>),
    /// Loaded from a persisted slot.
    Loaded(LoadedAnn),
}

/// Keep an exact recovery visible to request diagnostics.
#[derive(Debug)]
pub(crate) enum AnnSearch {
    Approximate(Vec<(u64, f32)>),
    Exact(Vec<(u64, f32)>),
}

impl AnnSearch {
    fn into_hits(self) -> Vec<(u64, f32)> {
        match self {
            Self::Approximate(hits) | Self::Exact(hits) => hits,
        }
    }
}

/// An ANN index over one `(chunk_id, vector)` set: either freshly built in
/// memory or loaded from a persisted slot. Both variants answer cosine
/// nearest-neighbour searches.
pub struct AnnIndex {
    kind: Option<Kind>,
    pool: Option<Arc<rayon::ThreadPool>>,
    dim: usize,
    count: usize,
    build_settings: AnnBuildSettings,
    // Dropped after the mapped graph.
    _disk_pin: Option<AnnSlotPin>,
}

impl std::fmt::Debug for AnnIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnnIndex")
            .field("dim", &self.dim)
            .field("count", &self.count)
            .field("build_settings", &self.build_settings)
            .finish_non_exhaustive()
    }
}

impl Drop for AnnIndex {
    fn drop(&mut self) {
        // HNSW parallelizes teardown as well as insertion. The graph needs
        // the same pool and can still read mmap files until this returns.
        if let Some(pool) = &self.pool {
            let kind = self.kind.take();
            pool.install(move || drop(kind));
        }
    }
}

impl AnnIndex {
    /// Builds an in-memory index over `rows` (parallel insert, default).
    ///
    /// The index owns its copy of the vectors; callers may drop `rows`
    /// afterwards. The graph is built with the pinned defaults (design §6)
    /// and switched to searching mode before returning.
    ///
    /// # Errors
    /// Zero `dim` or empty `rows`, a vector whose length differs from `dim`,
    /// or a `chunk_id` that does not fit into `usize`.
    pub fn build(rows: &[(u64, Arc<[f32]>)], dim: usize) -> Result<Self> {
        Self::build_with_settings(rows, dim, AnnBuildSettings::owner_defaults())
    }

    /// Builds a graph from the supplied checked construction recipe.
    ///
    /// # Errors
    /// Empty input, a zero or mismatched dimension, or an unrepresentable ID.
    pub fn build_with_settings(
        rows: &[(u64, Arc<[f32]>)],
        dim: usize,
        settings: AnnBuildSettings,
    ) -> Result<Self> {
        Self::build_inner(rows, dim, settings)
    }

    pub(super) fn build_with_cpu_pool(
        rows: &[(u64, Arc<[f32]>)],
        dim: usize,
        settings: AnnBuildSettings,
        cpu_pool: Option<&super::cpu::CpuPool>,
    ) -> Result<Self> {
        Self::in_pool(cpu_pool, || Self::build_inner(rows, dim, settings))
    }

    fn in_pool(
        cpu_pool: Option<&super::cpu::CpuPool>,
        build: impl FnOnce() -> Result<Self> + Send,
    ) -> Result<Self> {
        if let Some(cpu_pool) = cpu_pool {
            let pool = cpu_pool.acquire()?;
            let mut index = pool.install(build)?;
            index.pool = Some(pool);
            Ok(index)
        } else {
            build()
        }
    }

    fn build_inner(
        rows: &[(u64, Arc<[f32]>)],
        dim: usize,
        settings: AnnBuildSettings,
    ) -> Result<Self> {
        if dim == 0 {
            return Err(Error::internal("ann dimension is zero"));
        }
        if rows.is_empty() {
            return Err(Error::internal("ann build requires at least one vector"));
        }
        let mut items: Vec<(&[f32], usize)> = Vec::with_capacity(rows.len());
        for (id, vector) in rows {
            if vector.len() != dim {
                return Err(Error::internal(format!(
                    "ann vector dim {} does not match index dim {dim} (chunk {id})",
                    vector.len()
                )));
            }
            let id_usize = usize::try_from(*id)
                .map_err(|_| Error::internal("ann chunk_id does not fit usize"))?;
            items.push((vector.as_ref(), id_usize));
        }
        let mut hnsw = Hnsw::new(
            settings.m(),
            rows.len(),
            PERSISTED_LAYERS,
            settings.ef_construction(),
            DistCosine,
        );
        if items.len() <= SEQUENTIAL_BUILD_MAX {
            // `parallel_insert_slice` races on tiny point sets (a two-point
            // graph can lose a neighbour), and threads buy nothing here.
            for item in &items {
                hnsw.insert_slice(*item);
            }
        } else {
            hnsw.parallel_insert_slice(&items);
        }
        hnsw.set_searching_mode(true);
        Ok(Self {
            kind: Some(Kind::Built(hnsw)),
            pool: None,
            dim,
            count: rows.len(),
            build_settings: settings,
            _disk_pin: None,
        })
    }

    /// Searches the `fetch` nearest neighbours, best first.
    ///
    /// Scores are cosine similarities (`1 - distance`); ties break by
    /// ascending `chunk_id` (FR-1 contract). Panics from the underlying
    /// index surface as `Err` so callers can fall back to exact search
    /// (FR-5). If a bounded sample of upper layers proves the result
    /// missed better candidates, scan the graph vectors with exact cosine
    /// and a bounded top-k heap. This can take linear time.
    ///
    /// The historical cap limits the ef argument only: `hnsw_rs` promotes ef
    /// to fetch internally. Use [`Self::search_with_settings`] for explicit
    /// bounded-fetch admission. Neither API guarantees total query RSS.
    ///
    /// # Errors
    /// Empty `query` or a dimension mismatch with the index.
    pub fn search(&self, query: &[f32], fetch: usize) -> Result<Vec<(u64, f32)>> {
        self.search_checked(query, fetch, None, || Ok(()))
            .map(AnnSearch::into_hits)
    }

    /// Search using an immutable, checked per-call policy on the same graph.
    /// Search policy does not change graph identities or persisted data.
    /// The same exact recovery as [`Self::search`] applies after admission.
    ///
    /// # Errors
    /// Fetch exceeds the policy maximum, the query is empty or its dimension
    /// differs from the index, or HNSW panics (converted to an internal error).
    pub fn search_with_settings(
        &self,
        query: &[f32],
        fetch: usize,
        settings: &AnnSearchSettings,
    ) -> Result<Vec<(u64, f32)>> {
        self.search_checked(query, fetch, Some(settings), || Ok(()))
            .map(AnnSearch::into_hits)
    }

    pub(crate) fn search_checked(
        &self,
        query: &[f32],
        fetch: usize,
        settings: Option<&AnnSearchSettings>,
        check: impl Fn() -> Result<()>,
    ) -> Result<AnnSearch> {
        let ef = match settings {
            Some(settings) => settings.beam_for(fetch)?,
            None => ef_for(fetch),
        };
        self.search_inner(query, fetch, ef, check)
    }

    /// [`Self::search`] with an explicit `ef` beam (recall-vs-ef curve).
    #[cfg(test)]
    pub(crate) fn search_with_ef(
        &self,
        query: &[f32],
        fetch: usize,
        ef: usize,
    ) -> Result<Vec<(u64, f32)>> {
        self.search_inner(query, fetch, ef, || Ok(()))
            .map(AnnSearch::into_hits)
    }

    fn search_inner(
        &self,
        query: &[f32],
        fetch: usize,
        ef: usize,
        check: impl Fn() -> Result<()>,
    ) -> Result<AnnSearch> {
        if query.is_empty() {
            return Err(Error::internal("ann query vector is empty"));
        }
        if query.len() != self.dim {
            return Err(Error::internal(format!(
                "ann query dim {} does not match index dim {}",
                query.len(),
                self.dim
            )));
        }
        if fetch == 0 {
            return Ok(AnnSearch::Approximate(Vec::new()));
        }
        let kind = self
            .kind
            .as_ref()
            .ok_or_else(|| Error::internal("ANN graph is absent"))?;
        let search = |index: &Hnsw<'_, f32, DistCosine>| {
            run_unwind(|| search_graph(index, query, fetch, ef, &check))?
        };
        match kind {
            Kind::Built(index) => search(index),
            Kind::Loaded(loaded) => loaded.with_index(search),
        }
    }

    /// Persists this index under `key` via `store` (design §6).
    ///
    /// Only a built index can be dumped; the dump is published atomically by
    /// the store after the `READY` marker.
    ///
    /// # Errors
    /// The index is not built, its shape differs from the key, or publication fails.
    pub fn dump(&self, store: &AnnStore, key: &AnnKey) -> Result<AnnSlot> {
        self.dump_artifact(store, key.into())
    }

    pub(crate) fn dump_artifact(
        &self,
        store: &AnnStore,
        artifact: AnnArtifact<'_>,
    ) -> Result<AnnSlot> {
        let key = artifact.key;
        let Some(Kind::Built(hnsw)) = &self.kind else {
            return Err(Error::internal("ann dump requires a built index"));
        };
        if self.dim != key.dim || self.count != key.chunk_count {
            return Err(Error::internal(
                "ANN key shape does not match the built graph",
            ));
        }
        store.persist_artifact(artifact, self.build_settings, |dir| {
            let basename = run_unwind(|| hnsw.file_dump(dir, "index"))?
                .map_err(|err| Error::internal(format!("ann file_dump: {err}")))?;
            Ok(basename)
        })
    }

    /// Loads a persisted slot: mmap first, heap retry (design §5.2).
    ///
    /// # Errors
    /// The dump is unreadable or its actual graph differs from its metadata.
    pub fn load(slot: &AnnSlot) -> Result<Self> {
        Self::load_inner(slot, super::ann_store::MAX_ANN_FILE_BYTES)
    }

    pub(super) fn load_with_cpu_pool(
        slot: &AnnSlot,
        read_file_limit: u64,
        cpu_pool: Option<&super::cpu::CpuPool>,
    ) -> Result<Self> {
        Self::in_pool(cpu_pool, || Self::load_inner(slot, read_file_limit))
    }

    fn load_inner(slot: &AnnSlot, read_file_limit: u64) -> Result<Self> {
        if !super::ann_store::dump_within_read_budget(&slot.dir, read_file_limit)? {
            return Err(Error::Admission {
                message: "ANN dump exceeds the configured read file limit".into(),
            });
        }
        let settings = AnnBuildSettings::new(slot.meta.m, slot.meta.ef_construction)?;
        let loaded = match load_loaded(&slot.dir, true) {
            Ok(loaded) => loaded,
            Err(_) => load_loaded(&slot.dir, false)?,
        };
        let matches_meta = loaded.with_index(|index| {
            index.get_max_level() == PERSISTED_LAYERS
                && usize::from(index.get_max_nb_connection()) == settings.m()
                && index.get_ef_construction() == settings.ef_construction()
                && index.get_nb_point() == slot.meta.count
                && index.get_point_indexation().get_data_dimension() == slot.meta.dim
        });
        if !matches_meta {
            return Err(Error::internal("ANN dump does not match its metadata"));
        }
        Ok(Self {
            kind: Some(Kind::Loaded(loaded)),
            pool: None,
            dim: slot.meta.dim,
            count: slot.meta.count,
            build_settings: settings,
            _disk_pin: None,
        })
    }

    /// Construction settings of the built or verified loaded graph.
    #[must_use]
    pub fn build_settings(&self) -> AnnBuildSettings {
        self.build_settings
    }

    #[allow(clippy::used_underscore_binding)] // The pin is an ownership guard, never read.
    pub(crate) fn with_disk_pin(mut self, pin: AnnSlotPin) -> Self {
        self._disk_pin = Some(pin);
        self
    }

    /// Number of vectors in the graph.
    #[must_use]
    pub fn count(&self) -> usize {
        self.count
    }

    /// Estimated resident bytes: vectors plus graph overhead (design §8).
    #[must_use]
    pub fn estimated_bytes(&self) -> usize {
        ann_estimated_bytes(self.count, self.dim)
    }
}

fn search_graph(
    index: &Hnsw<'_, f32, DistCosine>,
    query: &[f32],
    fetch: usize,
    ef: usize,
    check: &impl Fn() -> Result<()>,
) -> Result<AnnSearch> {
    let neighbours = index.search(query, fetch, ef);
    if neighbours.len() == fetch
        && let Some(last) = neighbours.last()
        && missed_window(index, query, fetch, ef, last.distance)
    {
        let mut top = super::dense::TopK::new(query, fetch)?;
        let points = index.get_point_indexation();
        for level in 0..index.get_max_level() {
            for point in points.get_layer_iterator(level) {
                check()?;
                let id = u64::try_from(point.get_origin_id())
                    .map_err(|_| Error::internal("ANN chunk id does not fit u64"))?;
                top.push(id, point.get_v())?;
            }
        }
        return Ok(AnnSearch::Exact(top.finish()));
    }
    let mut out: Vec<(u64, f32)> = Vec::with_capacity(neighbours.len());
    for neighbour in neighbours {
        let Ok(id) = u64::try_from(neighbour.d_id) else {
            continue;
        };
        let score = 1.0 - neighbour.distance;
        if score.is_finite() {
            out.push((id, score));
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out.truncate(fetch);
    Ok(AnnSearch::Approximate(out))
}

/// HNSW returns increasing distances. A full window of points strictly
/// closer than its last hit proves at least one omission, even with overlap.
/// A negative check gives no guarantee that the answer is exact.
fn missed_window(
    index: &Hnsw<'_, f32, DistCosine>,
    query: &[f32],
    fetch: usize,
    ef: usize,
    last_distance: f32,
) -> bool {
    let points = index.get_point_indexation();
    let upper = index
        .get_nb_point()
        .saturating_sub(points.get_layer_nb_point(0));
    if upper.min(ef) < fetch {
        return false;
    }
    // Each point is stored once at its assigned level. Visit sparse levels
    // first, independently of the descent from the entry point.
    (1..=index.get_max_level_observed())
        .rev()
        .flat_map(|level| points.get_layer_iterator(usize::from(level)))
        .take(ef)
        .filter(|point| DistCosine.eval(query, point.get_v()) < last_distance)
        .take(fetch)
        .count()
        == fetch
}

/// Estimated resident bytes for `count` vectors of `dim` dimensions (design
/// §8): vectors plus a per-point graph overhead.
#[must_use]
pub(crate) fn ann_estimated_bytes(count: usize, dim: usize) -> usize {
    checked_ann_estimated_bytes(count, dim).unwrap_or(usize::MAX)
}

/// The same estimate with explicit overflow refusal for admission decisions.
#[must_use]
pub(crate) fn checked_ann_estimated_bytes(count: usize, dim: usize) -> Option<usize> {
    dim.checked_mul(std::mem::size_of::<f32>())
        .and_then(|bytes| bytes.checked_add(GRAPH_OVERHEAD_BYTES))
        .and_then(|per_point| count.checked_mul(per_point))
}

/// Loads a dump with `mmap` storage; panics and load errors are unified into
/// [`Error::Internal`].
fn load_loaded(dir: &Path, mmap: bool) -> Result<LoadedAnn> {
    let mut io = HnswIo::new(dir, "index");
    io.set_options(ReloadOptions::new(mmap));
    run_unwind(|| LoadedAnn::try_new(io, |io| io.load_hnsw::<f32, DistCosine>()))?
        .map_err(|err| Error::internal(format!("ann load (mmap={mmap}): {err}")))
}

/// Runs `f`, mapping any panic to [`Error::Internal`].
fn run_unwind<T>(f: impl FnOnce() -> T) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|payload| {
        let message = if let Some(message) = payload.downcast_ref::<&str>() {
            (*message).to_owned()
        } else if let Some(message) = payload.downcast_ref::<String>() {
            message.clone()
        } else {
            "unknown panic".to_owned()
        };
        Error::internal(format!("ann panic: {message}"))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::cast_precision_loss)]

    use std::sync::Arc;

    use tempfile::TempDir;

    use super::*;
    use crate::hybrid::ann_store::ANN_FORMAT_VERSION;

    const TEST_DIM: usize = 32;
    const TEST_COUNT: usize = 2000;

    fn lcg(state: &mut u64) -> f32 {
        *state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (((*state >> 32) as u32) as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    fn random_rows(count: usize, dim: usize) -> Vec<(u64, Arc<[f32]>)> {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        (0..count)
            .map(|i| {
                let mut vector: Vec<f32> = (0..dim).map(|_| lcg(&mut state)).collect();
                let norm = vector.iter().map(|x| x * x).sum::<f32>().sqrt();
                for x in &mut vector {
                    *x /= norm;
                }
                (i as u64, Arc::from(vector))
            })
            .collect()
    }

    fn key() -> AnnKey {
        AnnKey {
            project_id: 1,
            generation: 1,
            model_id: "test/model@d32".to_owned(),
            dim: TEST_DIM,
            chunk_count: TEST_COUNT,
            chunk_set_digest: "abcd1234".to_owned(),
            format_version: ANN_FORMAT_VERSION,
        }
    }

    fn exact_top_k(query: &[f32], rows: &[(u64, Arc<[f32]>)], fetch: usize) -> Vec<(u64, f32)> {
        crate::hybrid::dense::top_k(query, rows, fetch).expect("exact top_k")
    }

    #[test]
    fn ef_scales_with_fetch_and_caps() {
        assert_eq!(ef_for(0), 64);
        assert_eq!(ef_for(10), 64);
        assert_eq!(ef_for(50), 200);
        assert_eq!(ef_for(1000), 4_000);
        assert_eq!(ef_for(usize::MAX), 4096);
    }

    #[test]
    fn tied_upper_layer_distances_do_not_trigger_exact_recovery() {
        let rows: Vec<_> = (0..64).map(|id| (id, Arc::from([1.0, 0.0]))).collect();
        let index = AnnIndex::build(&rows, 2).unwrap();
        // The pinned level sequence promotes six of these identical points.
        let outcome = index.search_checked(&[1.0, 0.0], 1, None, || {
            Err(Error::internal("unexpected exact scan on a tie"))
        });
        assert!(matches!(outcome, Ok(AnnSearch::Approximate(hits)) if hits.len() == 1));
    }

    #[test]
    fn mmap_and_heap_load_agree_with_each_other() {
        let rows = random_rows(TEST_COUNT, TEST_DIM);
        let ann = AnnIndex::build(&rows, TEST_DIM).expect("build");
        let cache = TempDir::new().expect("cache");
        let store = AnnStore::new(cache.path().to_path_buf());
        let slot = ann.dump(&store, &key()).expect("dump");
        let query = &rows[0].1;

        let mmap = AnnIndex::load(&slot).expect("mmap load");
        let heap = AnnIndex {
            kind: Some(Kind::Loaded(
                load_loaded(&slot.dir, false).expect("heap load"),
            )),
            pool: None,
            dim: TEST_DIM,
            count: TEST_COUNT,
            build_settings: ann.build_settings(),
            _disk_pin: None,
        };
        let a = mmap.search(query, 10).expect("mmap search");
        let b = heap.search(query, 10).expect("heap search");
        assert_eq!(a, b);
    }

    #[test]
    fn corrupt_dump_load_errors_instead_of_panicking() {
        let rows = random_rows(TEST_COUNT, TEST_DIM);
        let ann = AnnIndex::build(&rows, TEST_DIM).expect("build");
        let cache = TempDir::new().expect("cache");
        let store = AnnStore::new(cache.path().to_path_buf());
        let slot = ann.dump(&store, &key()).expect("dump");
        std::fs::write(slot.dir.join("index.hnsw.graph"), b"garbage").expect("corrupt");
        assert!(load_loaded(&slot.dir, true).is_err());
        assert!(load_loaded(&slot.dir, false).is_err());
    }

    #[test]
    fn recall_vs_ef_curve_is_measured() {
        let rows = random_rows(TEST_COUNT, TEST_DIM);
        let ann = AnnIndex::build(&rows, TEST_DIM).expect("build");
        let queries: Vec<&[f32]> = rows[..100].iter().map(|(_, v)| v.as_ref()).collect();
        let exact: Vec<Vec<(u64, f32)>> = queries
            .iter()
            .map(|query| exact_top_k(query, &rows, 10))
            .collect();
        let mut observed = Vec::new();
        for ef in [16, 32, 64, 128, 256] {
            let settings = AnnSearchSettings::new(ef, ef, 1).expect("fixed beam");
            let mut total = 0.0;
            for (query, exact) in queries.iter().zip(&exact) {
                let hits = ann
                    .search_with_settings(query, 10, &settings)
                    .expect("configured search");
                assert_eq!(
                    hits,
                    ann.search_with_ef(query, 10, ef).expect("explicit beam")
                );
                let exact_ids: Vec<u64> = exact.iter().map(|(id, _)| *id).collect();
                let overlap = hits.iter().filter(|(id, _)| exact_ids.contains(id)).count();
                total += overlap as f64 / hits.len() as f64;
            }
            let mean = total / queries.len() as f64;
            observed.push((ef, mean));
            eprintln!("recall@10 ef={ef}: {mean:.4}");
        }
        let best = observed.last().expect("curve").1;
        assert!(best >= 0.95, "recall@10 at ef=256 too low: {best}");
    }
}
