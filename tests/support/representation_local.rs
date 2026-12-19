//! Offline #71 recording and replay with existing pinned local model files.
use super::{
    representation::{self, MatrixStages},
    support::bench,
};
use docsbase_memory::{
    error::{Error, Result},
    hybrid::{self, Reranker},
    vector_cache::Embedder,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, Mutex},
};

#[test]
fn replay_requires_the_same_role_bytes_model_and_order() {
    let source = Adapter::record(MatrixStages {
        embedder: Arc::new(super::MatrixEmbedder::default()),
        reranker: Arc::new(super::MatrixReranker::default()),
        rerank_pin: "test/model".into(),
    });
    let mut docs = vec!["alpha".into(), "beta".into()];
    let vectors = source.embed(&docs).unwrap();
    let scores = source.rerank("alpha", &docs, 2).unwrap();
    let mut replay = Adapter::replay(source.data.into_inner().unwrap());
    assert_eq!(replay.embed(&docs).unwrap(), vectors);
    assert!(replay.embed_query("alpha").is_err());
    assert_eq!(replay.rerank("alpha", &docs, 2).unwrap(), scores);
    assert!(replay.rerank("alpha", &docs, 1).is_err());
    docs.reverse();
    assert!(replay.embed(&docs).is_err());
    assert!(replay.rerank("alpha", &docs, 2).is_err());
    docs.reverse();
    replay.embedding_pin.push('x');
    assert!(replay.embed(&docs).is_err());
}

const EMBED: &str = "multilingual-e5-small";
const RANK: &str = "jina-reranker-v1-turbo-en";
const THREADS: i64 = 4;
const BATCH: i64 = 16;
type Scores = Vec<(usize, f32)>;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Recording {
    embedding_pin: String,
    rerank_pin: String,
    documents: BTreeMap<String, Vec<Vec<f32>>>,
    queries: BTreeMap<String, Vec<f32>>,
    scores: BTreeMap<String, Scores>,
}

struct Adapter {
    native: Option<MatrixStages>,
    embedding_pin: String,
    rerank_pin: String,
    data: Mutex<Recording>,
}

fn key(value: impl serde::Serialize) -> Result<String> {
    let bytes = serde_json::to_vec(&value).map_err(|_| Error::internal("encode recording key"))?;
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

impl Adapter {
    fn record(native: MatrixStages) -> Self {
        let mut adapter = Self::replay(Recording {
            embedding_pin: native.embedder.model_id().into(),
            rerank_pin: native.rerank_pin.clone(),
            ..Recording::default()
        });
        adapter.native = Some(native);
        adapter
    }
    fn replay(data: Recording) -> Self {
        Self {
            native: None,
            embedding_pin: data.embedding_pin.clone(),
            rerank_pin: data.rerank_pin.clone(),
            data: Mutex::new(data),
        }
    }
    fn observe<T: Clone>(
        &self,
        key: String,
        bank: impl FnOnce(&mut Recording) -> &mut BTreeMap<String, T>,
        run: impl FnOnce(&MatrixStages) -> Result<T>,
    ) -> Result<T> {
        // Never keep a recording lock across native work.
        let output = self.native.as_ref().map(run).transpose()?;
        let mut data = self
            .data
            .lock()
            .map_err(|_| Error::internal("recording lock poisoned"))?;
        let rows = bank(&mut data);
        if let Some(value) = output {
            if rows.insert(key, value.clone()).is_some() {
                return Err(Error::internal("duplicate recording key"));
            }
            Ok(value)
        } else {
            rows.get(&key)
                .cloned()
                .ok_or_else(|| Error::internal("no recording for these exact inputs"))
        }
    }
}

impl Embedder for Adapter {
    fn model_id(&self) -> &str {
        &self.embedding_pin
    }
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>> {
        self.observe(
            key(("document", self.model_id(), texts))?,
            |r| &mut r.documents,
            |s| s.embedder.embed(texts),
        )
    }
    fn embed_query(&self, text: &str) -> Result<Vec<f32>> {
        self.observe(
            key(("query", self.model_id(), text))?,
            |r| &mut r.queries,
            |s| s.embedder.embed_query(text),
        )
    }
}
impl Reranker for Adapter {
    fn rerank(&self, query: &str, docs: &[String], top_n: usize) -> Result<Scores> {
        self.observe(
            key(("rerank", &self.rerank_pin, query, docs, top_n))?,
            |r| &mut r.scores,
            |s| s.reranker.rerank(query, docs, top_n),
        )
    }
}

fn pins() -> anyhow::Result<(String, String)> {
    let embed = hybrid::models::entry(EMBED)?;
    let rerank = hybrid::models::entry(RANK)?;
    // Include full immutable revisions and prompt identity in the model
    // segment while retaining the benchmark's @d<width>@l2 suffix.
    Ok((
        format!(
            "fastembed/{EMBED}:{}:p{}@d384@l2",
            embed.revision, embed.prompt_version
        ),
        format!("fastembed/{RANK}:{}", rerank.revision),
    ))
}

fn provisioned() -> anyhow::Result<(Adapter, Value)> {
    let mut record = hybrid::config::ProviderRecord::new(true);
    record.params.insert("intra_threads".into(), THREADS.into());
    record.params.insert("batch_size".into(), BATCH.into());
    let providers = hybrid::ProvidersCfg::default().with("fastembed", record);
    let runtime = hybrid::runtime::resolve(&providers)?;
    let runtime_hash = blake3::hash(&std::fs::read(runtime)?).to_hex().to_string();
    let cfg = hybrid::resolve_embedding("fastembed", Some(EMBED), Some(384), true)?;
    let rank = hybrid::resolve_reranker("fastembed", Some(RANK), bench::RERANK_WINDOW)?;
    let embedder = hybrid::local::embedder(&cfg, &providers)?;
    let reranker = hybrid::local::reranker(&rank, &providers)?;
    let (embedding_pin, rerank_pin) = pins()?;
    let provenance = json!({"runtime_blake3":runtime_hash,"native_model_id":embedder.model_id(),
        "intra_threads":THREADS,"batch_size":BATCH,"max_length":hybrid::local::DEFAULT_MAX_LENGTH,
        "platform":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "cargo_lock_blake3":blake3::hash(include_bytes!("../../Cargo.lock")).to_hex().to_string()});
    let mut adapter = Adapter::record(MatrixStages {
        embedder,
        reranker,
        rerank_pin,
    });
    adapter
        .data
        .get_mut()
        .unwrap()
        .embedding_pin
        .clone_from(&embedding_pin);
    adapter.embedding_pin = embedding_pin;
    Ok((adapter, provenance))
}

fn observe(adapter: &Arc<Adapter>, scope: &str, revision: &str) -> anyhow::Result<Value> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/search-bench");
    let fixtures = bench::Fixtures::load(&root)?;
    let cases: Vec<_> = fixtures
        .cases
        .into_iter()
        .filter(|c| scope == "full" || ["hard-08", "hn-22"].contains(&c.id.as_str()))
        .collect();
    anyhow::ensure!(cases.len() == if scope == "full" { 193 } else { 2 });
    let env = bench::build_env(&root.join("corpus"), "local-matrix", 81..=81)?;
    let stages = MatrixStages {
        embedder: adapter.clone(),
        reranker: adapter.clone(),
        rerank_pin: adapter.rerank_pin.clone(),
    };
    let mut report =
        representation::run_matrix(&env, &cases, &stages, &fixtures.corpus_hash, revision)?;
    let mut observations = Vec::new();
    for group in ["rrf_controls", "runs"] {
        for row in report[group].take().as_array().unwrap() {
            let case = cases.iter().find(|c| row["case_id"] == c.id).unwrap();
            let citations: Vec<bench::Citation> = serde_json::from_value(row["citations"].clone())?;
            let metrics = bench::evaluate_case(&citations, case);
            let indexes: Vec<_> = citations
                .iter()
                .map(|citation| {
                    report["chunks"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .position(|c| {
                            c["path"] == citation.path
                                && c["heading_path"] == citation.heading_path
                                && c["lines"] == json!(citation.lines)
                        })
                        .expect("original citation")
                })
                .collect();
            observations.push(json!({"id":case.id,"class":case.class,"source":row["source"],
                "d":row["document_recipe"],"r":row["rerank_recipe"],"ranks":indexes,
                "pool_key":row["pool"]["key"],"pool_bytes":row["pool"]["input_bytes"],"pool_size":row["pool"]["top_n"],"metrics":metrics}));
        }
    }
    report["observations"] = observations.into();
    report["wire_requests"] = 0.into();
    report["phase"] = "local-representation".into();
    report["limits"]["candidate_pools"] =
        "original search windows, transformed reranker inputs".into();
    Ok(report)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Archive {
    scope: String,
    provenance: Value,
    recording: Recording,
    report: Value,
}

fn write_archive(path: &Path, data: &Archive) -> anyhow::Result<()> {
    let path = representation::outside_source_output(path)?;
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    let mut writer = flate2::write::GzEncoder::new(&mut file, flate2::Compression::default());
    serde_json::to_writer(&mut writer, data)?;
    writer.finish()?;
    file.persist_noclobber(&path)?;
    Ok(())
}

#[test]
#[ignore = "manual offline FastEmbed measurement, requires verified model and runtime files"]
fn record_local_matrix() -> anyhow::Result<()> {
    let revision = representation::clean_revision()?;
    let scope = std::env::var("DOCSBASE_MATRIX_SCOPE")?;
    anyhow::ensure!(matches!(scope.as_str(), "pilot" | "full"));
    let path =
        representation::outside_source_output(Path::new(&std::env::var("DOCSBASE_MATRIX_OUT")?))?;
    anyhow::ensure!(!path.exists());
    let (native, provenance) = provisioned()?;
    let adapter = Arc::new(native);
    let report = observe(&adapter, &scope, &revision)?;
    println!("{} {}", report["stats"], report["method_calls"]);
    let recording = Arc::into_inner(adapter).unwrap().data.into_inner().unwrap();
    write_archive(
        &path,
        &Archive {
            scope,
            provenance,
            recording,
            report,
        },
    )
}

#[test]
#[ignore = "manual deterministic replay, requires DOCSBASE_MATRIX_ARCHIVE"]
fn replay_local_matrix() -> anyhow::Result<()> {
    let file = std::fs::File::open(std::env::var("DOCSBASE_MATRIX_ARCHIVE")?)?;
    let archive: Archive = serde_json::from_reader(flate2::read::GzDecoder::new(file))?;
    let (embedding, rerank) = pins()?;
    assert_eq!(archive.recording.embedding_pin, embedding);
    assert_eq!(archive.recording.rerank_pin, rerank);
    let replay = Arc::new(Adapter::replay(archive.recording));
    let current = observe(
        &replay,
        &archive.scope,
        archive.report["source_revision"].as_str().unwrap(),
    )?;
    for field in [
        "stats",
        "method_calls",
        "corpus_hash",
        "queries_hash",
        "chunk_set_key",
        "banks",
        "query_bank_hash",
        "observations",
    ] {
        anyhow::ensure!(
            current[field] == archive.report[field],
            "replay drift in {field}"
        );
    }
    Ok(())
}
