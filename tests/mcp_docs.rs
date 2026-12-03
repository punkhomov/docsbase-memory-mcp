//! `list_docs` pagination, `read_neighbors` windows and `get_doc` path
//! containment (FR-23…FR-25, FR-32; I4).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use docsbase_memory::daemon::lifecycle::stop_daemon;
use docsbase_memory::error::Error;
use docsbase_memory::index::tantivy_index::MAX_HITS;
use docsbase_memory::ipc::client::Client;
use docsbase_memory::ipc::protocol::MAX_FRAME_BYTES;
use docsbase_memory::platform;

#[path = "support/transport.rs"]
mod test_transport;

struct Env {
    transport: test_transport::TestTransport,
    cache: TempDir,
    root: TempDir,
    #[cfg(unix)]
    outside: TempDir,
    daemon: Option<Child>,
}

impl Env {
    fn new(files: &[(&str, &str)]) -> Self {
        let cache = TempDir::new().expect("cache");
        let root = TempDir::new().expect("root");
        #[cfg(unix)]
        let outside = TempDir::new().expect("outside");
        for (rel, body) in files {
            write_file(root.path(), rel, body.as_bytes());
        }
        Self {
            transport: test_transport::TestTransport::new(160),
            cache,
            root,
            #[cfg(unix)]
            outside,
            daemon: None,
        }
    }

    fn cache(&self) -> &Path {
        self.cache.path()
    }

    fn root(&self) -> &Path {
        self.root.path()
    }

    #[cfg(unix)]
    fn outside(&self) -> &Path {
        self.outside.path()
    }

    fn cmd(&self) -> Command {
        let mut command = Command::new(daemon_bin());
        command
            .env("DOCSBASE_CACHE_DIR", self.cache())
            .env("DOCSBASE_CONFIG_DIR", self.cache().join("config"))
            .current_dir(self.root());
        command
    }

    fn index_with_cli(&self) {
        let output = self.cmd().arg("index").output().expect("index fixture");
        assert!(output.status.success(), "index fixture: {output:?}");
    }

    fn start_daemon(&mut self) {
        let child = self
            .cmd()
            .args(["serve", "--detached", "--grace-ms", "3000"])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn daemon");
        self.daemon = Some(child);
        assert!(
            wait_until(Duration::from_secs(10), || platform::exists(
                &platform::daemon_endpoint(self.cache())
            )),
            "socket must appear"
        );
    }

    fn client(&self) -> Client {
        for _ in 0..100 {
            if let Some(client) = Client::connect(&self.transport, self.cache()) {
                return client;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("daemon not connectable");
    }

    fn bound(&mut self) -> Client {
        let mut client = self.client();
        client.handshake(self.root()).expect("bind session");
        client
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = stop_daemon(self.cache());
        if let Some(child) = self.daemon.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn daemon_bin() -> PathBuf {
    assert_cmd::cargo::cargo_bin!("docsbase").to_path_buf()
}

fn write_file(root: &Path, rel: &str, bytes: &[u8]) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir");
    }
    fs::write(path, bytes).expect("write file");
}

fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

fn index_project(env: &Env) {
    let mut registry = env.client();
    registry.handshake_registry().expect("registry hello");
    registry
        .call_tool(
            "index_project",
            json!({ "path": env.root().to_str().expect("utf8") }),
        )
        .expect("index_project");
}

const GUIDE: &str = "# Guide\n\nintro MARKINTRO.\n\n## Alpha\n\nalpha MARKALPHA paragraph.\n\n## Beta\n\nbeta MARKBETA paragraph.\n\n## Gamma\n\ngamma MARKGAMMA paragraph.\n";

#[test]
fn search_docs_filters_block_list_tags() {
    let mut env = Env::new(&[
        (
            "block.md",
            "---\ntags:\n  - api\n  - docs\n---\n# Tagged\n\nwidgets\n",
        ),
        ("inline.md", "---\ntags: api\n---\n# Partial\n\nwidgets\n"),
        ("plain.md", "# Plain\n\nwidgets\n"),
    ]);
    env.start_daemon();
    index_project(&env);
    let mut client = env.bound();
    let hits = client
        .call_tool(
            "search_docs",
            json!({"query":"widgets", "tags":["api", "docs"]}),
        )
        .expect("search");
    let rows = hits.as_array().expect("hits");
    assert_eq!(
        rows.len(),
        1,
        "AND filter excludes partial and untagged docs: {hits}"
    );
    assert_eq!(rows[0]["path"], "block.md");
    assert_eq!(
        rows[0]["lines"],
        json!([6, 8]),
        "citation uses source file lines"
    );
    let missing = client
        .call_tool(
            "search_docs",
            json!({"query":"widgets", "tags":["api", "missing"]}),
        )
        .expect("missing tag");
    assert_eq!(missing, json!([]));
}

fn page(client: &mut Client, limit: usize, cursor: Option<&str>) -> Value {
    let args = match cursor {
        Some(cursor) => json!({ "limit": limit, "cursor": cursor }),
        None => json!({ "limit": limit }),
    };
    client.call_tool("list_docs", args).expect("list_docs")
}

fn paths_of(value: &Value) -> Vec<String> {
    value["docs"]
        .as_array()
        .expect("docs array")
        .iter()
        .map(|doc| doc["path"].as_str().expect("path").to_owned())
        .collect()
}

#[test]
fn pagination_stable() {
    let mut env = Env::new(&[]);
    for index in 1..=7 {
        write_file(
            env.root(),
            &format!("d/{index:02}.md"),
            format!("# Doc {index}\n\nbody {index} paginawidget.\n").as_bytes(),
        );
    }
    env.start_daemon();
    index_project(&env);
    let mut client = env.bound();

    let first = page(&mut client, 3, None);
    assert_eq!(paths_of(&first), vec!["d/01.md", "d/02.md", "d/03.md"]);
    let cursor = first["next_cursor"].as_str().expect("cursor").to_owned();
    assert_eq!(cursor, "d/03.md", "cursor is the last seen path");

    // A late insert before the cursor must not shift the remaining pages.
    write_file(
        env.root(),
        "d/00-new.md",
        b"# New\n\nlate insert paginawidget.\n",
    );
    // Wait until the watcher indexed it, otherwise the assertion is vacuous
    // (FR-15: search sees a new file within ~2 s).
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut visible = false;
    while Instant::now() < deadline {
        match client.call_tool("list_docs", json!({ "limit": 2 })) {
            Ok(page) if paths_of(&page).iter().any(|path| path == "d/00-new.md") => {
                visible = true;
                break;
            }
            Ok(_) => {}
            Err(Error::Project { message, .. }) if message.starts_with("another writer holds ") => {
            }
            Err(error) => panic!("list_docs: {error}"),
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(visible, "late insert must become visible before paging on");

    let second = page(&mut client, 3, Some(&cursor));
    assert_eq!(paths_of(&second), vec!["d/04.md", "d/05.md", "d/06.md"]);
    let cursor = second["next_cursor"].as_str().expect("cursor").to_owned();
    let third = page(&mut client, 3, Some(&cursor));
    assert_eq!(paths_of(&third), vec!["d/07.md"]);
    assert!(
        third["next_cursor"].is_null(),
        "last page has no cursor: {third}"
    );

    let mut all: Vec<String> = Vec::new();
    all.extend(paths_of(&first));
    all.extend(paths_of(&second));
    all.extend(paths_of(&third));
    let mut unique = all.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(
        unique.len(),
        all.len(),
        "no duplicates across pages: {all:?}"
    );
    assert!(!all.contains(&"d/00-new.md".to_owned()));
}

#[test]
fn list_docs_rejects_zero_limit() {
    let mut env = Env::new(&[("a.md", "# A\n\nbody.\n")]);
    env.start_daemon();
    let mut registry = env.client();
    registry.handshake_registry().expect("registry hello");
    registry
        .call_tool(
            "index_project",
            json!({ "path": env.root().to_str().expect("utf8") }),
        )
        .expect("index_project");
    let mut client = env.bound();
    let err = client
        .call_tool("list_docs", json!({ "limit": 0 }))
        .expect_err("zero limit must be a protocol error");
    assert!(
        err.to_string().contains("positive integer"),
        "unexpected error: {err}"
    );
}

#[test]
fn neighbors_window() {
    let mut env = Env::new(&[("guide.md", GUIDE)]);
    drop(docsbase_memory::store::Db::open(env.cache()).unwrap());
    env.start_daemon();
    index_project(&env);
    let mut client = env.bound();

    for (name, args) in [
        (
            "search_docs",
            json!({"query": "MARKBETA", "chunk_ref": true}),
        ),
        ("read_neighbors_at", json!({"chunk_ref": "unavailable"})),
    ] {
        assert!(matches!(
            client.call_tool(name, args),
            Err(Error::Protocol { .. })
        ));
    }

    let hits = client
        .call_tool("search_docs", json!({ "query": "MARKBETA", "limit": 1 }))
        .expect("search_docs");
    let chunk_id = hits[0]["chunk_id"].as_i64().expect("chunk_id");

    let window = client
        .call_tool(
            "read_neighbors",
            json!({ "chunk_id": chunk_id, "before": 1, "after": 1 }),
        )
        .expect("read_neighbors");
    let chunks = window.as_array().expect("chunks array");
    assert_eq!(chunks.len(), 3, "one chunk on each side: {window}");
    assert!(
        chunks[0]["text"]
            .as_str()
            .expect("text")
            .contains("MARKALPHA")
    );
    assert!(
        chunks[1]["text"]
            .as_str()
            .expect("text")
            .contains("MARKBETA")
    );
    assert_eq!(chunks[1]["chunk_id"], chunk_id);
    assert!(
        chunks[2]["text"]
            .as_str()
            .expect("text")
            .contains("MARKGAMMA")
    );
    assert!(chunks[0]["lines"].is_array() && chunks[0]["heading_path"].is_string());
}

#[cfg(unix)]
#[test]
fn get_doc_rejects_escape() {
    let mut env = Env::new(&[("ok.md", "# ok\n\nfine.\n")]);
    write_file(env.outside(), "secret.md", b"# secret\n\nclassified.\n");
    std::os::unix::fs::symlink(
        env.outside().join("secret.md"),
        env.root().join("escape.md"),
    )
    .expect("symlink");
    env.start_daemon();
    index_project(&env);
    let mut client = env.bound();

    let err = client
        .call_tool("get_doc", json!({ "path": "escape.md" }))
        .expect_err("symlink out of root must be rejected");
    let text = err.to_string();
    assert!(
        text.contains("outside") || text.contains("root"),
        "unexpected error: {text}"
    );

    let err = client
        .call_tool("get_doc", json!({ "path": "../secret.md" }))
        .expect_err("parent traversal must be rejected");
    assert!(err.to_string().contains("..") || err.to_string().contains("outside"));
}

#[test]
fn get_doc_outside_project() {
    let mut env = Env::new(&[("docs/hello.md", "# Hello\n\nhello world\n")]);
    env.start_daemon();
    index_project(&env);
    let mut client = env.bound();

    let doc = client
        .call_tool("get_doc", json!({ "path": "docs/hello.md" }))
        .expect("get_doc");
    assert_eq!(doc["path"], "docs/hello.md");
    assert_eq!(doc["content"], "# Hello\n\nhello world\n");

    for path in ["/etc/hostname", "docs/../outside.md", ""] {
        let err = client
            .call_tool("get_doc", json!({ "path": path }))
            .expect_err("path must be rejected");
        assert!(
            !err.to_string().is_empty(),
            "error message missing for {path:?}"
        );
    }
}

#[test]
fn get_doc_rejects_oversized_file() {
    let big = format!("# Big\n\n{}\n", "a".repeat(2048));
    let size = big.len();
    let mut env = Env::new(&[("big.md", big.as_str())]);
    write_file(env.root(), ".docsbase.toml", b"max_file_size = 1024\n");
    env.start_daemon();
    index_project(&env);
    let mut client = env.bound();

    let err = client
        .call_tool("get_doc", json!({ "path": "big.md" }))
        .expect_err("oversized document must be rejected");
    let text = err.to_string();
    assert!(
        text.contains("over max_file_size"),
        "unexpected error: {text}"
    );
    assert!(
        text.contains(&size.to_string()),
        "size missing from error: {text}"
    );

    // A file of exactly `max_file_size` bytes is still readable (`>`, not `>=`).
    let exact = format!("# S\n\n{}\n", "b".repeat(1024 - 6));
    assert_eq!(exact.len(), 1024);
    write_file(env.root(), "exact.md", exact.as_bytes());
    let doc = client
        .call_tool("get_doc", json!({ "path": "exact.md" }))
        .expect("at-limit document must be readable");
    assert_eq!(doc["size"], json!(1024));
}

#[test]
fn list_docs_limit_is_clamped() {
    let mut env = Env::new(&[]);
    for index in 0..=MAX_HITS {
        write_file(
            env.root(),
            &format!("d/{index:04}.md"),
            format!("# D{index}\n\nclamp page body.\n").as_bytes(),
        );
    }
    // The fixture build can outlast a blocking IPC read on Windows.
    env.index_with_cli();
    env.start_daemon();
    let mut client = env.bound();

    let value = page(&mut client, MAX_HITS + 5, None);
    let docs = value["docs"].as_array().expect("docs");
    assert_eq!(docs.len(), MAX_HITS, "limit must clamp to MAX_HITS");
    for (index, doc) in docs.iter().enumerate() {
        assert_eq!(doc["path"], format!("d/{index:04}.md"));
    }
    let cursor = value["next_cursor"]
        .as_str()
        .expect("clamped page must expose a cursor");
    assert_eq!(cursor, format!("d/{:04}.md", MAX_HITS - 1));
    let second = page(&mut client, 10, Some(cursor));
    assert_eq!(paths_of(&second), [format!("d/{MAX_HITS:04}.md")]);
    assert!(second["next_cursor"].is_null(), "unexpected page: {second}");
}

#[test]
fn get_doc_escaping_never_overflows_the_frame() {
    // JSON escaping expands control characters up to 6x; an accepted
    // max_file_size must still fail cleanly instead of emitting an
    // oversized frame (T45 review finding).
    let body = "\u{1}".repeat(MAX_FRAME_BYTES / 6 + 1);
    assert!(serde_json::to_vec(&body).expect("escaped body").len() > MAX_FRAME_BYTES + 1);
    let mut env = Env::new(&[
        ("control.md", "# Placeholder\n\nsmall indexed body\n"),
        ("small.md", "# Small\n\nconnection still usable\n"),
    ]);
    write_file(
        env.root(),
        ".docsbase.toml",
        format!("max_file_size = {}\n", body.len()).as_bytes(),
    );
    // Register/index only tiny documents. Replace the file before starting
    // the watcher: framing does not need to index megabytes of control bytes.
    env.index_with_cli();
    write_file(env.root(), "control.md", body.as_bytes());
    env.start_daemon();
    let mut client = env.bound();

    let err = client
        .call_tool("get_doc", json!({ "path": "control.md" }))
        .expect_err("oversized encoded response must be refused cleanly");
    let text = err.to_string();
    assert!(
        matches!(err, Error::Protocol { .. }),
        "daemon must return a bounded protocol error, got {err:?}"
    );
    assert!(text.contains("response frame"), "unexpected error: {text}");
    let small = client
        .call_tool("get_doc", json!({ "path": "small.md" }))
        .expect("connection must remain usable after the bounded error");
    assert_eq!(small["content"], "# Small\n\nconnection still usable\n");
}

/// Every opt-in `search_docs` key the daemon accepts must be advertised in the
/// tool schema: an agent builds calls from `tools/list`, not from our docs
/// (search-ux FR-8).
#[test]
fn search_docs_schema_advertises_every_post_filter_key() {
    let catalogue = docsbase_memory::mcp::tools::catalogue();
    let search = catalogue
        .iter()
        .find(|tool| tool.name == "search_docs")
        .expect("search_docs tool");
    let properties = search
        .input_schema
        .get("properties")
        .and_then(|value| value.as_object())
        .expect("properties");
    for key in [
        "query",
        "limit",
        "scope",
        "rerank",
        "explain",
        "snippet",
        "dedupe",
        "n_per_doc",
        "path_prefix",
        "tags",
    ] {
        assert!(
            properties.contains_key(key),
            "search_docs schema must advertise {key}: {:?}",
            properties.keys().collect::<Vec<_>>()
        );
    }
}

#[test]
fn ipc_scope_finds_a_match_beyond_the_old_global_window() {
    let mut env = Env::new(&[(
        "guide/answer.md",
        "---\ntags: api, docs\n---\n# Guide\n\nalpha filler filler filler filler filler filler filler filler\n",
    )]);
    for id in 0..12 {
        write_file(
            env.root.path(),
            &format!("outside-{id}.md"),
            b"# alpha\n\nalpha alpha alpha\n",
        );
    }
    env.start_daemon();
    index_project(&env);
    let mut client = env.bound();
    for mut args in [
        json!({"path_prefix":"guide/"}),
        json!({"tags":["api","docs"]}),
    ] {
        args["query"] = json!("alpha");
        args["limit"] = json!(1);
        let hits = client.call_tool("search_docs", args).expect("search");
        assert_eq!(hits.as_array().expect("hits").len(), 1);
        assert_eq!(hits[0]["path"], "guide/answer.md");
    }
}
