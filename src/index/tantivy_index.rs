//! Tantivy schema and per-project index handle (FR-19, FR-21; NFR-1).

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tantivy::collector::TopDocs;
use tantivy::index::SegmentComponent;
use tantivy::query::{BooleanQuery, ConstScoreQuery, Occur, QueryParser, TermSetQuery};
use tantivy::schema::{
    Field, IndexRecordOption, NumericOptions, Schema, TextFieldIndexing, TextOptions, Value,
};
use tantivy::termdict::TermMerger;
use tantivy::{
    DocSet, Index, IndexReader, IndexWriter, ReloadPolicy, Segment, SegmentReader, TERMINATED,
    TantivyDocument, Term,
};

use super::lexical_settings::{self, LexicalCollection, LexicalSettings};
use super::query::{QueryMode, prepare_final_query, prepare_query};

use crate::error::{Error, Result};
use crate::index::chunk::{CHUNK_OVERLAP, Chunk};
use crate::index::job::MAX_CHUNK_CHARS;
use crate::index::tokenizer::{self, IdentifierTokenizer};

mod staging;

/// In-process commit-fault budget, scoped by index-dir prefix (test seam:
/// the watcher arms it to model a commit that died mid-way; see
/// `tests/mcp_registry.rs::watcher_recovers_from_a_commit_failure`).
static INJECTED_COMMIT_FAULTS: Mutex<Option<(PathBuf, usize)>> = Mutex::new(None);

/// Arms `budget` injected commit failures for index dirs under `prefix`.
pub(crate) fn inject_commit_faults(prefix: &Path, budget: usize) {
    *INJECTED_COMMIT_FAULTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some((prefix.to_path_buf(), budget));
}

/// Env commit-fault budget (`DOCSBASE_INDEX_FAULT=commit:N` with
/// `DOCSBASE_INDEX_FAULT_ROOT=<prefix>`), remembering the consumed budget
/// across one-shot calls; inert unless both variables are set.
static INJECTED_ENV_COMMITS: Mutex<Option<(String, usize)>> = Mutex::new(None);

fn injected_commit_fault(dir: &Path) -> Option<Error> {
    {
        let mut guard = INJECTED_COMMIT_FAULTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((prefix, budget)) = guard.as_mut()
            && *budget > 0
            && dir.starts_with(prefix.as_path())
        {
            *budget -= 1;
            return Some(Error::internal(
                "injected index commit fault (DOCSBASE_INDEX_FAULT=commit)",
            ));
        }
    }
    let spec = std::env::var("DOCSBASE_INDEX_FAULT").ok()?;
    let prefix = std::env::var("DOCSBASE_INDEX_FAULT_ROOT").ok()?;
    let budget = spec.strip_prefix("commit:")?.parse::<usize>().ok()?;
    if !dir.starts_with(&prefix) {
        return None;
    }
    let mut guard = INJECTED_ENV_COMMITS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let entry = guard.get_or_insert_with(|| (prefix.clone(), budget));
    if entry.0 != prefix {
        *entry = (prefix, budget);
    }
    if entry.1 == 0 {
        return None;
    }
    entry.1 -= 1;
    Some(Error::internal(
        "injected index commit fault (DOCSBASE_INDEX_FAULT=commit)",
    ))
}

/// Upper bound for a single search's `limit`. Tantivy's top-k collector
/// allocates proportional to the requested limit, so an unbounded
/// client-supplied value would abort the shared daemon (final review C1).
pub const MAX_HITS: usize = 1_000;

/// Marker written when the on-disk index must be rebuilt from `SQLite` (T27).
/// It survives crashes: the wipe and reindex happen in the next job, and
/// reads refuse an index that still carries it.
pub const REBUILD_MARKER: &str = "docsbase.rebuild";

/// File recording the tokenizer pipeline version of the on-disk index
/// (FR-8): a missing (legacy) or mismatched file forces a rebuild.
pub const TOKENIZER_VERSION_FILE: &str = "docsbase.tokenizer_version";

/// A search hit: composite chunk id, owning document, BM25 score.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// Composite id `doc_id << 32 | seq`.
    pub chunk_id: u64,
    /// Owning document id.
    pub doc_id: i64,
    /// BM25 score.
    pub score: f32,
}

/// Composite chunk id used across the store and the index.
#[must_use]
pub fn chunk_id(doc_id: i64, seq: u32) -> u64 {
    debug_assert!(doc_id >= 0, "doc ids are positive row ids");
    debug_assert!(doc_id < (1_i64 << 32), "doc id must fit 32 bits");
    u64::try_from(doc_id)
        .unwrap_or(0)
        .wrapping_shl(32)
        .wrapping_add(u64::from(seq))
}

/// Splits a composite id back into `(doc_id, seq)` for citation joins.
#[must_use]
pub fn chunk_id_parts(chunk_id_value: u64) -> (i64, u32) {
    let doc_id = i64::try_from(chunk_id_value >> 32).unwrap_or(i64::MAX);
    let seq = u32::try_from(chunk_id_value & u64::from(u32::MAX)).unwrap_or(u32::MAX);
    (doc_id, seq)
}

#[derive(Debug, Clone, Copy)]
struct Fields {
    chunk_id: Field,
    doc_id: Field,
    text: Field,
    title: Field,
    heading_path: Field,
    identifiers: Field,
    text_len: Field,
}

/// Open tantivy index plus writer/reader; single writer per project (I5).
pub struct IndexHandle {
    /// Taken (set to `None`) when [`Drop`] settles background merges.
    writer: Option<IndexWriter>,
    search: ReadIndex,
    dir: PathBuf,
    recreated: bool,
}

impl Drop for IndexHandle {
    /// Waits for background merges before releasing the writer: tantivy's
    /// merge thread races with the next commit on `.managed.json`, which
    /// fails with `PermissionDenied` on Windows and can lose file
    /// registrations elsewhere (tantivy issue #2847). Waiting serializes
    /// every `.managed.json` update within the process.
    fn drop(&mut self) {
        if let Err(err) = self.settle_writer() {
            eprintln!("warning: waiting for index merges failed: {err}");
        }
    }
}

impl IndexHandle {
    /// Consumes the writer, reporting background merge failure before a
    /// caller treats the committed files as complete.
    pub(crate) fn finish(mut self) -> Result<()> {
        self.settle_writer()
    }

    fn settle_writer(&mut self) -> Result<()> {
        if let Some(writer) = self.writer.take() {
            writer.wait_merging_threads().map_err(tantivy_error)?;
        }
        Ok(())
    }

    /// Read-only recreation decision, before any writer or marker effects.
    pub(crate) fn needs_rebuild(dir: &Path) -> bool {
        !dir.join("meta.json").exists()
            || dir.join(REBUILD_MARKER).exists()
            || healing_marker_present(dir)
            || !tokenizer_version_matches(dir)
            || open_index(dir).map_or(true, |index| fields_from(&index.schema()).is_err())
    }

    pub(crate) fn open_existing_writer(
        dir: &Path,
        settings: super::writer_settings::IndexWriterSettings,
    ) -> Result<Self> {
        if dir.join(REBUILD_MARKER).exists() {
            return Err(Error::Index {
                path: Some(dir.to_owned()),
                message: "index requires a full rebuild before writing".to_owned(),
            });
        }
        let (index, _) = open_readable_index(dir)?;
        Self::open_writer(&index, dir, false, settings)
    }

    /// Opens the index in `dir`, creating it when absent.
    ///
    /// # Errors
    /// Returns [`Error::Internal`] on IO/tantivy failures or a schema mismatch.
    pub fn open_or_create(dir: &Path) -> Result<Self> {
        Self::open_or_create_with_settings(
            dir,
            super::writer_settings::IndexWriterSettings::owner_defaults(),
        )
    }

    /// Opens an index writer using the captured worker and arena policy.
    /// # Errors
    /// Returns the same I/O and Tantivy failures as [`Self::open_or_create`].
    pub fn open_or_create_with_settings(
        dir: &Path,
        writer_settings: super::writer_settings::IndexWriterSettings,
    ) -> Result<Self> {
        std::fs::create_dir_all(dir).map_err(|err| {
            Error::internal_with_source(format!("create index dir {}: {err}", dir.display()), err)
        })?;
        let marker = dir.join(REBUILD_MARKER);
        let mut recreated = false;
        let index = if dir.join("meta.json").exists() {
            match open_index(dir) {
                Ok(existing)
                    if fields_from(&existing.schema()).is_ok()
                        && !marker.exists()
                        && !healing_marker_present(dir)
                        && tokenizer_version_matches(dir) =>
                {
                    existing
                }
                Ok(existing) => {
                    // An index written by an older build, or one whose
                    // rebuild was interrupted: the directory is a derived
                    // cache, so recreate it and signal the caller to
                    // re-index from SQLite (T27).
                    drop(existing);
                    create_fresh(dir, &marker, writer_settings)?;
                    recreated = true;
                    open_index(dir)?
                }
                Err(err) => {
                    // Corrupt/truncated `meta.json` must not brick search and
                    // indexing forever: the derived cache is recreated and
                    // rebuilt (final review).
                    eprintln!(
                        "warning: index {} is unreadable ({err}); recreating",
                        dir.display()
                    );
                    create_fresh(dir, &marker, writer_settings)?;
                    recreated = true;
                    open_index(dir)?
                }
            }
        } else {
            // A brand-new directory cannot hold any chunks, so whatever
            // SQLite remembers must be re-added (covers manual deletion).
            // The marker is written *before* the index exists so even a hard
            // crash mid-creation leaves a durable rebuild requirement (T27).
            write_rebuild_marker(dir, &marker)?;
            write_tokenizer_version(dir)?;
            let index = Index::create_in_dir(dir, build_schema()).map_err(tantivy_error)?;
            register_tokenizer(&index);
            recreated = true;
            index
        };
        Self::open_writer(&index, dir, recreated, writer_settings)
    }

    /// Builds a new unpublished index under one cumulative byte allowance.
    /// The directory must be absent. Success settles all merge work. Workers
    /// still dropping after an error retain the generation lease.
    pub(crate) fn build_staged(
        dir: &Path,
        writer_settings: super::writer_settings::IndexWriterSettings,
        bytes: u64,
        lease: crate::platform::file_lease::ExclusiveFileLease,
        write: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<()> {
        use std::sync::Arc;
        use tantivy::directory::{Directory as _, MmapDirectory};

        let budget = Arc::new(staging::WriteBudget::new(bytes, lease));
        let result = (|| {
            std::fs::create_dir(dir).map_err(|err| {
                Error::internal_with_source(format!("create staged index {}", dir.display()), err)
            })?;
            let directory = MmapDirectory::open(dir)
                .map_err(tantivy::TantivyError::from)
                .map_err(tantivy_error)?;
            let directory = staging::StagingDirectory::new(directory, budget.clone());
            for (name, data) in [
                (REBUILD_MARKER, b"rebuild required\n".as_slice()),
                (
                    TOKENIZER_VERSION_FILE,
                    format!("{}\n", tokenizer::TOKENIZER_VERSION).as_bytes(),
                ),
            ] {
                directory
                    .atomic_write(Path::new(name), data)
                    .map_err(|err| {
                        Error::internal_with_source(format!("write staged index {name}"), err)
                    })?;
            }
            let index = Index::builder()
                .schema(build_schema())
                .open_or_create(directory)
                .map_err(tantivy_error)?;
            register_tokenizer(&index);
            let mut writer = Self::open_writer(&index, dir, true, writer_settings)?;
            write(&mut writer)?;
            if let Some(error) = injected_commit_fault(dir) {
                return Err(error);
            }
            // The scratch marker is already present. A failed commit must
            // not use the live-index path that writes a sibling marker.
            writer.writer_mut()?.commit().map_err(tantivy_error)?;
            writer.finish()
        })();
        if budget.exhausted() {
            return Err(Error::Admission {
                message: "staged Tantivy write exceeds its disk reservation".into(),
            });
        }
        result?;
        let marker = dir.join(REBUILD_MARKER);
        std::fs::remove_file(&marker)
            .map_err(|err| Error::internal_with_source(format!("remove {}", marker.display()), err))
    }

    fn open_writer(
        index: &Index,
        dir: &Path,
        recreated: bool,
        writer_settings: super::writer_settings::IndexWriterSettings,
    ) -> Result<Self> {
        let fields = fields_from(&index.schema())?;
        let writer: IndexWriter = index
            .writer_with_options(writer_settings.options())
            .map_err(tantivy_error)?;
        let search = ReadIndex::from_index(index, fields, lexical_settings::standalone()?)?;

        Ok(Self {
            writer: Some(writer),
            search,
            dir: dir.to_path_buf(),
            recreated,
        })
    }

    /// True when the index was created fresh or a stale/incomplete one was
    /// replaced on open: callers must rebuild from `SQLite` instead of trusting
    /// incremental state. Survives crashes via [`REBUILD_MARKER`].
    #[must_use]
    pub fn was_recreated(&self) -> bool {
        self.recreated
    }

    /// Clears [`REBUILD_MARKER`] after a successful full rebuild.
    ///
    /// # Errors
    /// Returns [`Error::Internal`] when the marker cannot be removed.
    pub fn mark_rebuilt(&mut self) -> Result<()> {
        if let Some(healing) = healing_marker(&self.dir) {
            match std::fs::remove_file(&healing) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => eprintln!(
                    "warning: cannot remove rebuild marker {}: {err}",
                    healing.display()
                ),
            }
        }
        let marker = self.dir.join(REBUILD_MARKER);
        match std::fs::remove_file(&marker) {
            Ok(()) => {
                self.recreated = false;
                Ok(())
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                self.recreated = false;
                Ok(())
            }
            Err(err) => Err(Error::internal_with_source(
                format!("remove {}: {err}", marker.display()),
                err,
            )),
        }
    }

    /// Reader for the current index generation (used by read-only CLI paths).
    #[must_use]
    pub fn reader(&self) -> &IndexReader {
        &self.search.reader
    }

    /// Adds chunks to the pending segment (visible after [`Self::commit`]).
    ///
    /// # Errors
    /// Returns [`Error::Internal`] when tantivy rejects a document.
    pub fn add_chunks(&mut self, chunks: &[Chunk]) -> Result<()> {
        for chunk in chunks {
            let mut document = TantivyDocument::new();
            document.add_u64(
                self.search.fields.chunk_id,
                chunk_id(chunk.doc_id, chunk.seq),
            );
            document.add_i64(self.search.fields.doc_id, chunk.doc_id);
            document.add_text(self.search.fields.text, &chunk.text);
            // The title field carries the document-level heading (outermost
            // breadcrumb entry), not the deepest one (T10 minor, T27).
            document.add_text(
                self.search.fields.title,
                chunk.heading_path.first().map_or("", String::as_str),
            );
            document.add_text(
                self.search.fields.heading_path,
                chunk.heading_path.join(" > "),
            );
            document.add_text(
                self.search.fields.identifiers,
                extract_identifiers(&chunk.text),
            );
            document.add_u64(
                self.search.fields.text_len,
                u64::try_from(chunk.text.chars().count()).unwrap_or(u64::MAX),
            );
            self.writer_mut()?
                .add_document(document)
                .map_err(tantivy_error)?;
        }
        Ok(())
    }

    /// Writer access after construction; `None` only after [`Drop`] settled
    /// the handle, which no caller can observe.
    fn writer_mut(&mut self) -> Result<&mut IndexWriter> {
        self.writer
            .as_mut()
            .ok_or_else(|| Error::internal("index writer already settled"))
    }

    /// Deletes every chunk of `doc_id` (visible after [`Self::commit`]).
    pub fn delete_doc(&self, doc_id: i64) {
        if let Some(writer) = &self.writer {
            writer.delete_term(Term::from_field_i64(self.search.fields.doc_id, doc_id));
        }
    }

    /// Commits pending operations and reloads the reader.
    ///
    /// A failed commit is not retried in place: tantivy opens every file with
    /// `create_new`, so files left by a half-applied commit make the next
    /// attempt fail with `FileAlreadyExists` forever (CI flake family,
    /// tantivy #2847). The index is marked for recreation instead and the
    /// caller's next open rebuilds it from `SQLite` (T27).
    ///
    /// # Errors
    /// Returns [`Error::Internal`] when commit or reload fails.
    pub fn commit(&mut self) -> Result<()> {
        if let Some(error) = injected_commit_fault(&self.dir) {
            self.mark_needs_rebuild("an injected commit fault");
            return Err(error);
        }
        let outcome = match self.writer_mut() {
            Ok(writer) => writer.commit().map_err(tantivy_error),
            Err(err) => Err(err),
        };
        match outcome {
            Ok(_) => {
                self.search.reader.reload().map_err(tantivy_error)?;
                Ok(())
            }
            Err(err) => {
                self.mark_needs_rebuild(&err.to_string());
                Err(err)
            }
        }
    }

    /// Writes [`REBUILD_MARKER`] so the next open recreates the directory and
    /// the caller rebuilds from `SQLite` (best effort: a failure to write the
    /// marker still surfaces the original commit error).
    fn mark_needs_rebuild(&mut self, reason: &str) {
        write_healing_marker(&self.dir);
        let marker = self.dir.join(REBUILD_MARKER);
        if let Err(err) = write_rebuild_marker(&self.dir, &marker) {
            eprintln!(
                "warning: cannot mark index {} for rebuild after {reason}: {err}",
                self.dir.display()
            );
        }
    }

    /// Runs a BM25 search over all fields with identifier boosts.
    ///
    /// # Errors
    /// Returns [`Error::Query`] for an unparsable query and [`Error::Internal`]
    /// for search failures.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        self.search_with_mode(query, limit, QueryMode::Syntax)
    }

    /// Searches with an explicit query interpretation and existing field boosts.
    ///
    /// # Errors
    /// Returns [`Error::Query`] for invalid syntax or literal input without
    /// searchable terms, and [`Error::Internal`] for index/search failures.
    pub fn search_with_mode(&self, query: &str, limit: usize, mode: QueryMode) -> Result<Vec<Hit>> {
        self.search.search_with_mode(query, limit, mode)
    }
}

/// Read-only handle for search-only consumers (CLI snapshots, FR-30).
pub struct ReadIndex {
    reader: IndexReader,
    parser: QueryParser,
    fields: Fields,
    collection: LexicalCollection,
}

impl ReadIndex {
    /// Opens an existing index without creating a writer (I5-friendly).
    ///
    /// # Errors
    /// Returns [`Error::Internal`] when the index is missing or unreadable.
    pub fn open(dir: &Path) -> Result<Self> {
        Self::open_with_settings(dir, lexical_settings::standalone()?)
    }

    pub(crate) fn open_with_settings(dir: &Path, settings: LexicalSettings) -> Result<Self> {
        let (index, fields) = open_readable_index(dir)?;
        Self::from_index(&index, fields, settings)
    }

    fn from_index(index: &Index, fields: Fields, settings: LexicalSettings) -> Result<Self> {
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()
            .map_err(tantivy_error)?;
        let parser = build_parser(index, &fields, settings);
        Ok(Self {
            reader,
            parser,
            fields,
            collection: settings.collection,
        })
    }

    /// Checks readable segments while the caller holds the project read lease.
    /// The lease excludes the index writer and its merge/GC work. Observers
    /// open the same segment components as a searcher without creating a
    /// Tantivy metadata lock file or allocating a store-block cache.
    pub(crate) fn check_health_with_project_lease(dir: &Path) -> Result<()> {
        let (index, _) = open_readable_index(dir)?;
        for segment in index.searchable_segments().map_err(tantivy_error)? {
            open_searchable_segment(&segment)?
                .get_store_reader(0)
                .map_err(|error| tantivy_error(error.into()))?;
        }
        Ok(())
    }

    /// Checks every active segment component, including lexical positions that
    /// may remain unread while validating the ID fields.
    pub(crate) fn verify_segment_checksums(
        dir: &Path,
        mut check: impl FnMut() -> Result<()>,
    ) -> Result<()> {
        let (index, _) = open_readable_index(dir)?;
        let directory = index.directory();
        // Segment metadata identifies active files even if a damaged managed
        // inventory omits one of them.
        let metas = index.load_metas().map_err(tantivy_error)?;
        if !metas.persisted_custom_extensions.is_empty() {
            return Err(Error::internal("unexpected Tantivy segment plugins"));
        }
        for segment in metas.segments {
            // Tantivy 0.27 lists candidate paths including temporary stores
            // and absent delete bitsets. Require every live built-in file.
            for component in [
                SegmentComponent::Postings,
                SegmentComponent::Positions,
                SegmentComponent::FastFields,
                SegmentComponent::FieldNorms,
                SegmentComponent::Terms,
                SegmentComponent::Store,
                SegmentComponent::Delete,
            ] {
                if component == SegmentComponent::Delete && !segment.has_deletes() {
                    continue;
                }
                check()?;
                let path = segment.relative_path(component);
                if !directory
                    .validate_checksum(&path)
                    .map_err(|error| tantivy_error(error.into()))?
                {
                    return Err(Error::internal("Tantivy segment checksum mismatch"));
                }
            }
        }
        Ok(())
    }

    /// Compares live Tantivy documents with ordered SQLite chunk IDs under the
    /// caller's pair lease. Working storage follows the segment count.
    pub(crate) fn verify_chunk_ids(
        dir: &Path,
        mut expected: impl FnMut() -> Result<Option<u64>>,
    ) -> Result<()> {
        let (index, fields) = open_readable_index(dir)?;
        let segments = index
            .searchable_segments()
            .map_err(tantivy_error)?
            .iter()
            .map(|segment| {
                let reader = open_searchable_segment(segment)?;
                let ids = reader
                    .inverted_index(fields.chunk_id)
                    .map_err(tantivy_error)?;
                let store = reader
                    .get_store_reader(1)
                    .map_err(|error| tantivy_error(error.into()))?;
                Ok((reader, ids, store))
            })
            .collect::<Result<Vec<_>>>()?;
        let total: u64 = segments
            .iter()
            .map(|(reader, _, _)| u64::from(reader.num_docs()))
            .sum();
        let streams = segments
            .iter()
            .map(|(_, ids, _)| ids.terms().stream())
            .collect::<std::io::Result<Vec<_>>>()
            .map_err(|error| tantivy_error(error.into()))?;
        let mut terms = TermMerger::new(streams);
        let mismatch = || Error::internal("SQLite and Tantivy chunk IDs do not match");
        let mut verified = 0u64;
        while terms.advance() {
            // Tantivy orders unsigned numeric keys by their big-endian bytes.
            let id = u64::from_be_bytes(terms.key().try_into().map_err(|_| mismatch())?);
            let mut found = false;
            for (ordinal, info) in terms.current_segment_ords_and_term_infos() {
                let (reader, ids, store) = segments.get(ordinal).ok_or_else(mismatch)?;
                let mut postings = ids
                    .read_postings_from_terminfo(&info, IndexRecordOption::Basic)
                    .map_err(|error| tantivy_error(error.into()))?;
                let mut doc = postings.doc();
                while doc != TERMINATED {
                    if !reader.is_deleted(doc) {
                        if found || expected()? != Some(id) {
                            return Err(mismatch());
                        }
                        let stored: TantivyDocument = store.get(doc).map_err(tantivy_error)?;
                        if stored
                            .get_first(fields.chunk_id)
                            .and_then(|value| value.as_u64())
                            != Some(id)
                            || stored
                                .get_first(fields.doc_id)
                                .and_then(|value| value.as_i64())
                                != Some(chunk_id_parts(id).0)
                        {
                            return Err(mismatch());
                        }
                        found = true;
                        verified += 1;
                    }
                    doc = postings.advance();
                }
            }
        }
        // The live count also detects a Tantivy document missing the ID field.
        if verified != total || expected()?.is_some() {
            return Err(mismatch());
        }
        Ok(())
    }

    /// Searches within an explicit document set before top-k collection.
    /// The scope contributes zero score; BM25 statistics remain corpus-wide.
    ///
    /// # Errors
    /// Same query/index failures as [`Self::search_with_mode`].
    pub fn search_scoped(
        &self,
        query: &str,
        limit: usize,
        mode: QueryMode,
        documents: &[i64],
    ) -> Result<Vec<Hit>> {
        search_reader(
            self,
            query,
            limit,
            mode,
            Some(documents),
            prepare_final_query,
        )
    }

    /// Preserve the broad candidate generator for fusion and model reranking.
    pub(crate) fn search_candidates(
        &self,
        query: &str,
        limit: usize,
        mode: QueryMode,
        documents: Option<&[i64]>,
    ) -> Result<Vec<Hit>> {
        search_reader(self, query, limit, mode, documents, prepare_query)
    }

    /// Reader for the snapshot.
    #[must_use]
    pub fn reader(&self) -> &IndexReader {
        &self.reader
    }

    /// Runs a BM25 search over all fields with identifier boosts.
    ///
    /// # Errors
    /// Returns [`Error::Query`] for an unparsable query and [`Error::Internal`]
    /// for search failures.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        self.search_with_mode(query, limit, QueryMode::Syntax)
    }

    /// Searches with an explicit query interpretation and existing field boosts.
    ///
    /// # Errors
    /// Returns [`Error::Query`] for invalid syntax or literal input without
    /// searchable terms, and [`Error::Internal`] for index/search failures.
    pub fn search_with_mode(&self, query: &str, limit: usize, mode: QueryMode) -> Result<Vec<Hit>> {
        search_reader(self, query, limit, mode, None, prepare_final_query)
    }
}

fn open_searchable_segment(segment: &Segment) -> Result<SegmentReader> {
    // SegmentReader treats positions as optional. Our text fields
    // require them for phrase queries.
    let _positions = segment
        .open_read(SegmentComponent::Positions)
        .map_err(|error| tantivy_error(error.into()))?;
    SegmentReader::open(segment).map_err(tantivy_error)
}

fn search_reader(
    index: &ReadIndex,
    query: &str,
    limit: usize,
    mode: QueryMode,
    documents: Option<&[i64]>,
    prepare: fn(&QueryParser, &str, QueryMode) -> Result<Box<dyn tantivy::query::Query>>,
) -> Result<Vec<Hit>> {
    if query.trim().is_empty() {
        return Err(Error::Query {
            message: "empty query".to_owned(),
        });
    }
    if limit == 0 {
        return Ok(Vec::new());
    }
    let limit = limit.min(MAX_HITS);
    let fields = &index.fields;
    let parsed = prepare(&index.parser, query, mode)?;
    let parsed = if let Some(documents) = documents {
        let terms = documents
            .iter()
            .map(|id| Term::from_field_i64(fields.doc_id, *id));
        // TermSetQuery has constant score 1; explicitly zero it to preserve
        // lexical scores and the long-chunk penalty's stopping bound.
        Box::new(BooleanQuery::new(vec![
            (Occur::Must, parsed),
            (
                Occur::Must,
                Box::new(ConstScoreQuery::new(
                    Box::new(TermSetQuery::new(terms)),
                    0.0,
                )),
            ),
        ])) as Box<dyn tantivy::query::Query>
    } else {
        parsed
    };
    let searcher = index.reader.searcher();
    // Over-fetch so the long-chunk penalty can reorder before truncation, and
    // widen while an unseen document could still beat the k-th final score
    // (SQ17): an unseen raw score is at most `min_raw_fetched`, and the
    // validated penalty never raises a raw score, so once the
    // k-th final score is >= it, the top-k is settled.
    let total = usize::try_from(searcher.num_docs()).unwrap_or(usize::MAX);
    let mut fetch = index.collection.initial_fetch(limit, total);
    let mut hits = loop {
        let top = searcher
            .search(&parsed, &TopDocs::with_limit(fetch).order_by_score())
            .map_err(tantivy_error)?;
        let exhausted = top.len() < fetch || fetch >= total;
        let min_raw = top.last().map_or(0.0, |(score, _)| *score);
        let mut hits = Vec::with_capacity(top.len());
        for (score, address) in top {
            if !score.is_finite() {
                return Err(Error::Query {
                    message: "query produced a non-finite lexical score".into(),
                });
            }
            let document: TantivyDocument = searcher.doc(address).map_err(tantivy_error)?;
            let chunk = document
                .get_first(fields.chunk_id)
                .and_then(|value| value.as_u64())
                .ok_or_else(|| {
                    Error::internal(format!("index doc {address:?}: missing chunk_id"))
                })?;
            let doc = document
                .get_first(fields.doc_id)
                .and_then(|value| value.as_i64())
                .ok_or_else(|| Error::internal(format!("index doc {address:?}: missing doc_id")))?;
            let text_len = document
                .get_first(fields.text_len)
                .and_then(|value| value.as_u64())
                .ok_or_else(|| {
                    Error::internal(format!("index doc {address:?}: missing text_len"))
                })?;
            let score = if text_len > (MAX_CHUNK_CHARS + CHUNK_OVERLAP) as u64 {
                score * index.collection.long_chunk_penalty
            } else {
                score
            };
            hits.push(Hit {
                chunk_id: chunk,
                doc_id: doc,
                score,
            });
        }
        hits.sort_by(|left, right| {
            right
                .score
                .partial_cmp(&left.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let settled = exhausted || hits.get(limit - 1).is_none_or(|hit| hit.score >= min_raw);
        if settled {
            break hits;
        }
        let next = index.collection.widen(fetch, total);
        if next == fetch {
            break hits;
        }
        fetch = next;
    };
    hits.truncate(limit);
    Ok(hits)
}

/// Retries directory removal for readers that briefly hold locks (Windows
/// mmaps): success returns immediately, only exhaustion returns the last
/// error. Early return (not a `last_error` accumulator checked after the
/// loop) so a transient failure followed by success cannot surface a stale
/// error — regression: the first version of this loop `break`ed on success
/// but still reported the earlier failure.
fn remove_dir_all_retry(
    dir: &Path,
    attempts: u32,
    pause: Duration,
    remove: &dyn Fn(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        match remove(dir) {
            Ok(()) => return Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(err) => {
                attempt += 1;
                if attempt >= attempts {
                    return Err(err);
                }
                std::thread::sleep(pause);
            }
        }
    }
}

/// Removes a stale index directory and creates a current-schema one with the
/// rebuild marker already in place.
fn create_fresh(
    dir: &Path,
    marker: &Path,
    settings: super::writer_settings::IndexWriterSettings,
) -> Result<()> {
    // Windows: a concurrent reader may still hold mmaps, so `remove_dir_all`
    // fails with `AccessDenied` until it drops (searches are short). Bounded
    // retries give readers time instead of failing the batch outright.
    let (attempts, pause) = settings.removal();
    // Before the directory goes away: the reader must keep seeing "needs to be
    // rebuilt" while the heal runs, not "index is missing".
    write_healing_marker(dir);
    remove_dir_all_retry(dir, attempts, pause, &|dir| std::fs::remove_dir_all(dir)).map_err(
        |err| {
            Error::internal_with_source(
                format!(
                    "remove stale index {} after {attempts} attempts: {err}",
                    dir.display()
                ),
                err,
            )
        },
    )?;
    std::fs::create_dir_all(dir).map_err(|err| {
        Error::internal_with_source(format!("recreate index dir {}: {err}", dir.display()), err)
    })?;
    // Marker and version first: a crash before `meta.json` exists must still
    // be seen as "needs rebuild" by the next open (T27, FR-8).
    write_rebuild_marker(dir, marker)?;
    write_tokenizer_version(dir)?;
    let index = Index::create_in_dir(dir, build_schema()).map_err(tantivy_error)?;
    register_tokenizer(&index);
    drop(index);
    Ok(())
}

/// Records the current tokenizer pipeline version in the index directory.
/// Writes the pipeline version file. Callers write the rebuild marker first,
/// so a failure here still forces a full recreate on the next open (no
/// rollback of the fresh directory is needed; SQ19 note).
fn write_tokenizer_version(dir: &Path) -> Result<()> {
    let path = dir.join(TOKENIZER_VERSION_FILE);
    std::fs::write(&path, format!("{}\n", tokenizer::TOKENIZER_VERSION))
        .map_err(|err| Error::internal_with_source(format!("write {}: {err}", path.display()), err))
}

fn tokenizer_version(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join(TOKENIZER_VERSION_FILE))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// True when the on-disk index was written by the current pipeline; a missing
/// (legacy) or unparsable file counts as a mismatch (FR-8).
#[must_use]
fn tokenizer_version_matches(dir: &Path) -> bool {
    tokenizer_version(dir)
        .and_then(|value| value.parse::<u32>().ok())
        .is_some_and(|version| version == tokenizer::TOKENIZER_VERSION)
}

/// Sibling marker of the index directory (`<project>/docsbase.rebuild`).
///
/// The in-directory marker cannot cover the healing window: `create_fresh`
/// removes the whole directory, so between the removal and the marker rewrite a
/// reader saw a bare "index is missing" instead of the rebuild state. The
/// sibling lives in the project directory, which the heal never deletes, so the
/// rebuild state is visible for the entire window (Windows CI,
/// `watcher_recovers_from_a_commit_failure`).
fn healing_marker(dir: &Path) -> Option<PathBuf> {
    dir.parent().map(|parent| parent.join(REBUILD_MARKER))
}

/// True while either marker says the index is not usable yet.
fn healing_marker_present(dir: &Path) -> bool {
    dir.join(REBUILD_MARKER).exists() || healing_marker(dir).is_some_and(|marker| marker.exists())
}

/// Best-effort sibling marker write: the in-directory marker is the durable
/// one, this only keeps the healing window readable.
fn write_healing_marker(dir: &Path) {
    let Some(marker) = healing_marker(dir) else {
        return;
    };
    if let Err(err) = std::fs::write(&marker, b"rebuild required\n") {
        eprintln!(
            "warning: cannot write rebuild marker {}: {err}",
            marker.display()
        );
    }
}

fn write_rebuild_marker(dir: &Path, marker: &Path) -> Result<()> {
    if let Err(err) = std::fs::write(marker, b"rebuild required\n") {
        // Without the marker the empty index would look current; delete it so
        // the next open recreates it (T27).
        let _ = std::fs::remove_dir_all(dir);
        return Err(Error::internal_with_source(
            format!("write rebuild marker {}: {err}", marker.display()),
            err,
        ));
    }
    Ok(())
}

fn open_readable_index(dir: &Path) -> Result<(Index, Fields)> {
    if healing_marker_present(dir) {
        return Err(Error::Project {
            message: format!("index {} needs to be rebuilt", dir.display()),
            instruction: Some("run `docsbase index` to rebuild".to_owned()),
        });
    }
    if !dir.join("meta.json").exists() {
        // SQ19 (SQ5 burn-down): report the absence instead of a
        // confusing "pipeline unknown" mismatch.
        return Err(Error::Project {
            message: format!("index {} is missing", dir.display()),
            instruction: Some("run `docsbase index` to rebuild".to_owned()),
        });
    }
    if !tokenizer_version_matches(dir) {
        let found = tokenizer_version(dir).unwrap_or_else(|| "unknown".to_owned());
        return Err(Error::Project {
            message: format!(
                "index {} was built by tokenizer pipeline {found}, current is {}",
                dir.display(),
                tokenizer::TOKENIZER_VERSION
            ),
            instruction: Some("run `docsbase index` to rebuild".to_owned()),
        });
    }
    let index = open_index(dir)?;
    let fields = fields_from(&index.schema()).map_err(|err| Error::Project {
        message: format!("index {} uses an outdated schema: {err}", dir.display()),
        instruction: Some("run `docsbase index` to rebuild".to_owned()),
    })?;
    Ok((index, fields))
}

fn open_index(dir: &Path) -> Result<Index> {
    let index = Index::open_in_dir(dir).map_err(tantivy_error)?;
    register_tokenizer(&index);
    Ok(index)
}

fn register_tokenizer(index: &Index) {
    index
        .tokenizers()
        .register(tokenizer::NAME, IdentifierTokenizer::default());
}

/// Field boosts (FR-11). SQ8 sweep: `title 3.0 / heading 2.5` and
/// `identifiers 3.5` variants produce identical per-class golden metrics
/// (all achievable classes saturated at `hit_rate`/`ndcg` 1.0; `cjk`/`arabic`
/// pending SQ10/SQ11), so the least-biased values are kept and guarded by
/// `tests/search_bench.rs::metrics_match_baseline` (successor of the retired
/// search-quality gate).
fn build_parser(index: &Index, fields: &Fields, weights: LexicalSettings) -> QueryParser {
    let mut parser = QueryParser::for_index(
        index,
        vec![
            fields.text,
            fields.title,
            fields.heading_path,
            fields.identifiers,
        ],
    );
    parser.set_field_boost(fields.text, weights.text);
    parser.set_field_boost(fields.title, weights.title);
    parser.set_field_boost(fields.heading_path, weights.heading);
    parser.set_field_boost(fields.identifiers, weights.identifiers);
    parser
}

fn build_schema() -> Schema {
    let text = TextOptions::default().set_indexing_options(
        TextFieldIndexing::default()
            .set_tokenizer(tokenizer::NAME)
            .set_index_option(IndexRecordOption::WithFreqsAndPositions),
    );
    let numeric = NumericOptions::default().set_stored().set_indexed();

    let mut builder = Schema::builder();
    builder.add_u64_field("chunk_id", numeric.clone());
    builder.add_i64_field("doc_id", numeric.clone());
    builder.add_u64_field("text_len", numeric);
    builder.add_text_field("text", text.clone());
    builder.add_text_field("title", text.clone());
    builder.add_text_field("heading_path", text.clone());
    builder.add_text_field("identifiers", text);
    builder.build()
}

fn fields_from(schema: &Schema) -> Result<Fields> {
    let get = |name: &str| -> Result<Field> {
        schema
            .get_field(name)
            .map_err(|err| Error::internal(format!("schema field {name}: {err}")))
    };
    Ok(Fields {
        chunk_id: get("chunk_id")?,
        doc_id: get("doc_id")?,
        text: get("text")?,
        title: get("title")?,
        heading_path: get("heading_path")?,
        identifiers: get("identifiers")?,
        text_len: get("text_len")?,
    })
}

fn extract_identifiers(text: &str) -> String {
    text.split_whitespace()
        .filter(|word| {
            word.chars().any(char::is_alphanumeric) && word.chars().any(|ch| !ch.is_alphanumeric())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn tantivy_error(err: tantivy::TantivyError) -> Error {
    Error::internal_with_source(format!("tantivy: {err}"), err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    #[test]
    fn captured_writer_policy_starts_two_real_indexing_workers() {
        use std::sync::{Arc, Condvar, Mutex, mpsc};
        use std::thread;
        use tantivy::tokenizer::Tokenizer;

        use crate::config::Config;

        #[derive(Clone)]
        struct WorkerProbe {
            entered: mpsc::Sender<thread::ThreadId>,
            release: Arc<(Mutex<bool>, Condvar)>,
            tokenizer: IdentifierTokenizer,
        }

        impl Tokenizer for WorkerProbe {
            type TokenStream<'a> = tokenizer::IdentifierTokenStream;

            fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
                self.entered.send(thread::current().id()).unwrap();
                let (released, ready) = &*self.release;
                let guarded = released.lock().unwrap();
                drop(
                    ready
                        .wait_timeout_while(guarded, crate::test_wait::watchdog_secs(10), |value| {
                            !*value
                        })
                        .unwrap(),
                );
                self.tokenizer.token_stream(text)
            }
        }

        let global = tempfile::tempdir().unwrap();
        let default = Config::global_from(global.path()).unwrap();
        std::fs::write(
            global.path().join("config.toml"),
            "config_version = 2\n[index.writer]\nheap_bytes = 30000000\nworker_threads = 2\nmerge_threads = 1\n",
        )
        .unwrap();
        let policy = Config::global_from(global.path()).unwrap();
        assert_ne!(policy.index_writer, default.index_writer);
        assert!(!policy.changes_dense_state(&default));

        let mut index = IndexHandle::open_or_create_with_settings(
            &global.path().join("tantivy"),
            policy.index_writer,
        )
        .unwrap();
        let (entered, workers) = mpsc::channel();
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let writer = index.writer.as_ref().unwrap();
        writer.index().tokenizers().register(
            tokenizer::NAME,
            WorkerProbe {
                entered,
                release: release.clone(),
                tokenizer: IdentifierTokenizer::default(),
            },
        );
        let text = index.search.fields.text;
        writer
            .add_document(tantivy::doc!(text => "first probe"))
            .unwrap();
        writer
            .add_document(tantivy::doc!(text => "second probe"))
            .unwrap();
        let first = workers.recv_timeout(crate::test_wait::watchdog_secs(5));
        let second = workers.recv_timeout(crate::test_wait::watchdog_secs(5));
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        assert_ne!(first.unwrap(), second.unwrap());
        index.commit().unwrap();
    }
    /// Scripted removal backend: replays queued outcomes, counts calls.
    struct Script {
        outcomes: RefCell<VecDeque<std::io::Result<()>>>,
        calls: Cell<usize>,
    }

    impl Script {
        fn remove(&self, _dir: &Path) -> std::io::Result<()> {
            self.calls.set(self.calls.get() + 1);
            self.outcomes
                .borrow_mut()
                .pop_front()
                .expect("removal script exhausted")
        }
    }

    fn denied() -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "reader holds a mmap",
        ))
    }

    #[test]
    fn retry_succeeds_after_a_transient_failure() {
        // Regression: the first version reported the earlier failure even
        // when a later attempt succeeded (stale `last_error` accumulator).
        let script = Script {
            outcomes: RefCell::new(VecDeque::from([denied(), Ok(())])),
            calls: Cell::new(0),
        };
        let dir = Path::new("index");
        assert!(remove_dir_all_retry(dir, 20, Duration::ZERO, &|dir| script.remove(dir)).is_ok());
        assert_eq!(script.calls.get(), 2);
    }

    #[test]
    fn retry_treats_missing_dir_as_success() {
        // A concurrent deleter winning the race is the desired end state.
        let missing = |_dir: &Path| -> std::io::Result<()> {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "already gone",
            ))
        };
        let dir = Path::new("index");
        assert!(remove_dir_all_retry(dir, 20, Duration::ZERO, &missing).is_ok());
    }

    #[test]
    fn retry_returns_the_last_error_on_exhaustion() {
        let script = Script {
            outcomes: RefCell::new(VecDeque::from([denied(), denied(), denied()])),
            calls: Cell::new(0),
        };
        let dir = Path::new("index");
        let err = remove_dir_all_retry(dir, 3, Duration::ZERO, &|dir| script.remove(dir))
            .expect_err("three failures against a budget of three must surface the error");
        assert_eq!(err.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(script.calls.get(), 3);
    }

    #[cfg(windows)]
    #[test]
    fn stale_index_recovery_uses_the_resolved_removal_budget() {
        use std::os::windows::fs::OpenOptionsExt as _;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

        let temp = tempfile::tempdir().unwrap();
        let index = temp.path().join("index");
        std::fs::create_dir(&index).unwrap();
        let metadata = index.join("meta.json");
        std::fs::write(&metadata, "interrupted index").unwrap();
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&metadata)
            .unwrap();
        std::fs::write(
            temp.path().join("config.toml"),
            "config_version = 2\n[index.writer]\nremove_attempts = 2\nremove_retry_delay_ms = 0\n",
        )
        .unwrap();
        let config = crate::config::Config::global_from(temp.path()).unwrap();

        let error = IndexHandle::open_or_create_with_settings(&index, config.index_writer)
            .err()
            .expect("native reader sharing mode excludes removal");
        assert!(error.to_string().contains("after 2 attempts"), "{error}");
        assert!(healing_marker_present(&index));
        assert!(metadata.exists());

        drop(reader);
        let recovered =
            IndexHandle::open_or_create_with_settings(&index, config.index_writer).unwrap();
        assert!(index.join(REBUILD_MARKER).exists());
        drop(recovered);
    }

    #[test]
    fn retry_succeeds_on_the_first_attempt() {
        let script = Script {
            outcomes: RefCell::new(VecDeque::from([Ok(())])),
            calls: Cell::new(0),
        };
        let dir = Path::new("index");
        assert!(remove_dir_all_retry(dir, 20, Duration::ZERO, &|dir| script.remove(dir)).is_ok());
        assert_eq!(script.calls.get(), 1);
    }
}

#[test]
fn segment_checksums_reject_unknown_plugins() {
    let dir = tempfile::tempdir().unwrap();
    let mut index = IndexHandle::open_or_create(dir.path()).unwrap();
    index.mark_rebuilt().unwrap();
    drop(index);
    let verify = || ReadIndex::verify_segment_checksums(dir.path(), || Ok(()));
    verify().unwrap();

    let path = dir.path().join("meta.json");
    let mut meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    meta["persisted_custom_extensions"] = serde_json::json!(["extra"]);
    std::fs::write(path, serde_json::to_vec(&meta).unwrap()).unwrap();
    let error = verify().unwrap_err();
    assert!(
        error
            .to_string()
            .contains("unexpected Tantivy segment plugins"),
        "{error}"
    );
}

#[test]
fn chunk_id_verification_checks_live_postings_across_segments() {
    let dir = tempfile::tempdir().unwrap();
    let mut index = IndexHandle::open_or_create(dir.path()).unwrap();
    let fields = index.search.fields;
    let document = |doc| tantivy::doc!(fields.chunk_id => chunk_id(doc, 0), fields.doc_id => doc);
    let writer = index.writer.as_ref().unwrap();
    writer.set_merge_policy(Box::new(tantivy::merge_policy::NoMergePolicy));
    writer.add_document(document(1)).unwrap();
    writer.add_document(document(2)).unwrap();
    index.commit().unwrap();
    index.mark_rebuilt().unwrap();

    let writer = index.writer.as_ref().unwrap();
    writer.delete_term(Term::from_field_u64(fields.chunk_id, chunk_id(2, 0)));
    writer.add_document(document(3)).unwrap();
    index.commit().unwrap();
    let verify = || {
        let mut expected = [chunk_id(1, 0), chunk_id(3, 0)].into_iter();
        ReadIndex::verify_chunk_ids(dir.path(), || Ok(expected.next()))
    };
    verify().unwrap();

    let writer = index.writer.as_ref().unwrap();
    writer.delete_term(Term::from_field_u64(fields.chunk_id, chunk_id(3, 0)));
    writer.add_document(document(1)).unwrap();
    index.commit().unwrap();
    let error = verify().unwrap_err();
    assert!(error.to_string().contains("chunk IDs"), "{error}");
}
