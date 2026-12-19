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
use sha2::{Digest, Sha256};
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
    let missing = replay.embed_query("alpha").unwrap_err().to_string();
    assert!(missing.contains(&key(("query", replay.model_id(), "alpha")).unwrap()));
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
                .ok_or_else(|| Error::internal(format!("missing recording for input key {key}")))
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
    let mut results = BTreeMap::<Arm, Vec<bench::CaseReport>>::new();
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
            if adapter.native.is_none() {
                let arm = (
                    serde_json::from_value(row["source"].clone())?,
                    row["document_recipe"] == report["recipes"]["context"],
                    row["rerank_recipe"] == report["recipes"]["context"],
                );
                results.entry(arm).or_default().push(bench::CaseReport {
                    id: case.id.clone(),
                    class: case.class.clone(),
                    k: case.k,
                    metrics: metrics.clone(),
                    early: bench::early_metrics(&citations, case),
                    ranks: citations,
                });
            }
            observations.push(json!({"id":case.id,"class":case.class,"source":row["source"],
                "d":row["document_recipe"],"r":row["rerank_recipe"],"ranks":indexes,
                "pool_key":row["pool"]["key"],"pool_bytes":row["pool"]["input_bytes"],"pool_size":row["pool"]["top_n"],"metrics":metrics}));
        }
    }
    if adapter.native.is_none() {
        for (arm, result) in comparisons(results) {
            println!("comparison {}", json!({"arm":arm, "result":result}));
        }
        dense_diagnostics(adapter, &env, &cases, &report)?;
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

fn write_archive(path: &Path, data: &Archive) -> anyhow::Result<String> {
    let path = representation::outside_source_output(path)?;
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    let mut writer = flate2::write::GzEncoder::new(&mut file, flate2::Compression::default());
    serde_json::to_writer(&mut writer, data)?;
    writer.finish()?;
    let digest = format!("{:x}", Sha256::digest(std::fs::read(file.path())?));
    file.persist_noclobber(&path)?;
    Ok(digest)
}

// Pin the compressed bytes separately. This also covers inactive scores,
// model/runtime provenance and any extra rows never requested by replay.
fn read_archive(path: &Path, expected: &str) -> anyhow::Result<Archive> {
    let bytes = std::fs::read(path)?;
    anyhow::ensure!(
        format!("{:x}", Sha256::digest(&bytes)) == expected,
        "archive SHA-256 mismatch"
    );
    let archive: Archive = serde_json::from_reader(flate2::read::GzDecoder::new(&bytes[..]))?;
    anyhow::ensure!(
        matches!(archive.scope.as_str(), "pilot" | "full"),
        "unknown archive scope"
    );
    Ok(archive)
}

fn verify_report(current: &Value, stored: &Value) -> anyhow::Result<()> {
    // Apply the same JSON round trip to both sets of floating-point metrics.
    let current: Value = serde_json::from_slice(&serde_json::to_vec(current)?)?;
    anyhow::ensure!(
        current.as_object().unwrap().len() == stored.as_object().unwrap().len(),
        "report shape drift"
    );
    for (field, value) in current.as_object().unwrap() {
        anyhow::ensure!(Some(value) == stored.get(field), "replay drift in {field}");
    }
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
    let digest = write_archive(
        &path,
        &Archive {
            scope,
            provenance,
            recording,
            report,
        },
    )?;
    println!("DOCSBASE_MATRIX_SHA256={digest}");
    Ok(())
}

#[test]
#[ignore = "manual deterministic replay with a pinned SHA-256"]
fn replay_local_matrix() -> anyhow::Result<()> {
    let archive = match (
        std::env::var_os("DOCSBASE_MATRIX_ARCHIVE"),
        std::env::var_os("DOCSBASE_MATRIX_SHA256"),
    ) {
        (None, None) => reviewed_archive()?,
        (Some(path), Some(digest)) => read_archive(Path::new(&path), &digest.to_string_lossy())?,
        _ => anyhow::bail!("set both DOCSBASE_MATRIX_ARCHIVE and DOCSBASE_MATRIX_SHA256"),
    };
    let (embedding, rerank) = pins()?;
    assert_eq!(archive.recording.embedding_pin, embedding);
    assert_eq!(archive.recording.rerank_pin, rerank);
    let replay = Arc::new(Adapter::replay(archive.recording));
    let current = observe(
        &replay,
        &archive.scope,
        archive.report["source_revision"].as_str().unwrap(),
    )?;
    verify_report(&current, &archive.report)
}

#[test]
fn replay_checks_citations_qrels_limits_and_all_score_bytes() {
    let report = json!({
        "chunks":[{"path":"answer.md"},{"path":"trap.md"}],
        "queries":[{"case":{"k":1}}], "limits":{"rerank_window":50},
        "embedding_pin":"emb", "rerank_pin":"rank",
        "observations":[{"ranks":[0],"metrics":{"mrr":1.0/7.0}}]
    });
    let stored: Value = serde_json::from_slice(&serde_json::to_vec(&report).unwrap()).unwrap();
    verify_report(&report, &stored).unwrap();
    for field in ["chunks", "queries", "limits", "embedding_pin", "rerank_pin"] {
        let mut changed = stored.clone();
        if field == "chunks" {
            changed[field].as_array_mut().unwrap().reverse();
        } else {
            changed[field] = Value::Null;
        }
        assert!(verify_report(&report, &changed).is_err(), "{field}");
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.gz");
    let mut archive = Archive {
        scope: "pilot".into(),
        provenance: json!({"runtime_blake3":"test"}),
        recording: Recording::default(),
        report,
    };
    archive
        .recording
        .scores
        .insert("pool".into(), vec![(0, 1.0), (1, 0.1)]);
    let digest = write_archive(&path, &archive).unwrap();
    assert!(write_archive(&path, &archive).is_err());
    read_archive(&path, &digest).unwrap();
    archive.recording.scores.get_mut("pool").unwrap()[1].1 = 0.2;
    let changed = dir.path().join("b.gz");
    write_archive(&changed, &archive).unwrap();
    assert!(matches!(read_archive(&changed, &digest), Err(e) if e.to_string().contains("SHA-256")));
}

// Replay-only advisory output. The two flags select context for the
// document and reranker respectively. FR-14 quality checks skip latency.
type Arm = (bench::ConfigId, bool, bool);
fn comparisons(results: BTreeMap<Arm, Vec<bench::CaseReport>>) -> BTreeMap<Arm, Value> {
    let reports: BTreeMap<_, _> = results
        .into_iter()
        .map(|(arm, cases)| {
            let slices =
                bench::aggregate_slices(cases.iter().map(|c| (c.class.as_str(), &c.metrics)));
            (
                arm,
                bench::ConfigReport {
                    cases,
                    slices,
                    latency: bench::LatencyReport {
                        p50_ms: 0.0,
                        p95_ms: 0.0,
                    },
                },
            )
        })
        .collect();
    reports
        .iter()
        .map(|(&arm, current)| {
            let base = &reports[&(arm.0, false, false)];
            let failures = bench::config_failures(arm.0, base, current);
            (arm, json!({"slices":current.slices,"failures":failures}))
        })
        .collect()
}

// Inspect cosine alone before fusion. Reuse recorded vectors and the real
// chunk IDs for ties. Only the frozen unique-body corpus is supported.
fn dense_diagnostics(
    replay: &Adapter,
    env: &bench::BenchEnv,
    cases: &[bench::QueryCase],
    report: &Value,
) -> anyhow::Result<()> {
    let ids: BTreeMap<_, _> =
        docsbase_memory::store::repo::chunk_hashes(env.db.connection(), env.project.id)?
            .into_iter()
            .map(|(id, hash)| (hash, id))
            .collect();
    let mut chunks: Vec<_> = report["chunks"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .collect();
    anyhow::ensure!(
        ids.len() == chunks.len(),
        "dense diagnostic requires unique bodies"
    );
    chunks.sort_by_key(|(_, c)| c["raw_input"].as_str().unwrap());
    let by_id: BTreeMap<_, _> = chunks
        .iter()
        .map(|&(index, c)| (ids[c["raw_input_hash"].as_str().unwrap()], index))
        .collect();
    for field in ["raw_input", "context_input"] {
        let texts: Vec<_> = chunks
            .iter()
            .map(|(_, c)| c[field].as_str().unwrap().to_owned())
            .collect();
        let rows: Vec<_> = chunks
            .iter()
            .zip(replay.embed(&texts)?)
            .map(|((_, c), v)| (ids[c["raw_input_hash"].as_str().unwrap()], v))
            .collect();
        for case in cases {
            let query = replay.embed_query(&case.query)?;
            let top = hybrid::dense::top_k(&query, &rows, case.k)?;
            let ranks: Vec<_> = top.iter().map(|(id, _)| by_id[id]).collect();
            let citations: Vec<_> = top
                .iter()
                .map(|(id, _)| {
                    let mut c = report["chunks"][by_id[id]].clone();
                    c["chunk_id"] = (*id).into();
                    serde_json::from_value(c)
                })
                .collect::<serde_json::Result<_>>()?;
            let metrics = bench::evaluate_case(&citations, case);
            println!(
                "dense {}",
                json!({"id":case.id,"class":case.class,"d":field,
                "ranks":ranks, "metrics":metrics})
            );
        }
    }
    Ok(())
}

#[test]
fn local_diagnostics_compare_each_arm_with_its_own_control() {
    let metrics = bench::evaluate_case(&[], &super::cases()[0]);
    let mut results = BTreeMap::new();
    for config in [bench::ConfigId::Rrf, bench::ConfigId::RrfRerank] {
        for context in [false, true] {
            let mut m = metrics.clone();
            m.hit = !context && config == bench::ConfigId::Rrf;
            results.insert(
                (config, context, false),
                vec![bench::CaseReport {
                    id: "one".into(),
                    class: "probe".into(),
                    k: 3,
                    ranks: vec![],
                    metrics: m,
                    early: bench::early_metrics(&[], &super::cases()[0]),
                }],
            );
        }
    }
    let comparisons = comparisons(results);
    let rrf = &comparisons[&(bench::ConfigId::Rrf, true, false)];
    assert!(
        rrf["failures"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["kind"] == "HitDrop")
    );
    assert_eq!(
        comparisons[&(bench::ConfigId::RrfRerank, true, false)]["failures"],
        json!([])
    );
}

fn reviewed_archive() -> anyhow::Result<Archive> {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/search-bench/representation");
    let digest = std::fs::read_to_string(dir.join("full.sha256"))?;
    read_archive(&dir.join("full.json.gz"), digest.trim())
}

#[test]
fn reviewed_local_archive_has_the_complete_factorial_run() {
    let archive = reviewed_archive().unwrap();
    assert_eq!(archive.scope, "full");
    let report = &archive.report;
    assert_eq!(report["stats"]["queries"], 193);
    assert_eq!(report["stats"]["chunks"], 327);
    assert_eq!(archive.recording.documents.len(), 2);
    assert_eq!(
        report["method_calls"]["query"],
        archive.recording.queries.len()
    );
    assert_eq!(
        report["method_calls"]["rerank"],
        archive.recording.scores.len()
    );
    let mut cases = BTreeMap::<_, std::collections::BTreeSet<_>>::new();
    for row in report["observations"].as_array().unwrap() {
        let arms = cases.entry(row["id"].as_str().unwrap()).or_default();
        assert!(arms.insert((
            row["source"].as_str().unwrap(),
            row["d"].as_str().unwrap(),
            row["r"].as_str()
        )));
        assert!(
            row["ranks"]
                .as_array()
                .unwrap()
                .iter()
                .all(|i| i.as_u64().unwrap() < 327)
        );
    }
    assert_eq!(cases.len(), 193);
    assert!(cases.values().all(|arms| arms.len() == 10));
}
