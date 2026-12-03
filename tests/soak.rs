//! Concurrency soak (SC-5, NFR-5): three agents and a watcher against one
//! daemon, checking for corruption, lost updates, fd/thread growth and
//! unresolved lease churn.
//!
//! Ignored by default: the weekly workflow runs it for an hour (`SOAK_SECS=3600`), a
//! short local run uses e.g. `SOAK_SECS=10 cargo test --test soak -- --ignored`.

#[path = "support/search_visibility.rs"]
mod search_visibility;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::TempDir;

use docsbase_memory::daemon::lifecycle::{daemon_pid, stop_daemon};
use docsbase_memory::error::Error;
use docsbase_memory::ipc::client::Client;
use docsbase_memory::platform;
use docsbase_memory::store::DB_FILE;

const DEFAULT_SOAK_SECS: u64 = 3_600;
const AGENTS: usize = 3;
const RETRY_BUDGET: Duration = Duration::from_secs(10);
const RETRY_INTERVAL: Duration = Duration::from_millis(100);
const CONFIG_BUSY: &str =
    "project configuration is busy; retry after the current index operation or reload settles";
const FRESHNESS_BUDGET: Duration = Duration::from_secs(5);
/// Files each agent rewrites in rotation; a bounded corpus keeps a full
/// index well inside the freshness budget for the whole hour (NFR-1 allows
/// 30 s per 1000 files, so unbounded growth would starve the watcher).
const NOTE_SLOTS: usize = 32;

#[path = "support/transport.rs"]
mod test_transport;

struct Env {
    transport: test_transport::TestTransport,
    cache: TempDir,
    root: TempDir,
    daemon: Option<Child>,
}

impl Env {
    fn new() -> Self {
        let cache = TempDir::new().expect("cache");
        let root = TempDir::new().expect("root");
        write_file(root.path(), "watch.md", b"# Watch\n\ninitial soakwidget.\n");
        Self {
            transport: test_transport::TestTransport::new(160),
            cache,
            root,
            daemon: None,
        }
    }

    fn cache(&self) -> &Path {
        self.cache.path()
    }

    fn root(&self) -> &Path {
        self.root.path()
    }

    fn cmd(&self) -> Command {
        let mut command = Command::new(daemon_bin());
        command
            .env("DOCSBASE_CACHE_DIR", self.cache())
            .env("DOCSBASE_CONFIG_DIR", self.cache().join("config"))
            .current_dir(self.root());
        command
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
            wait_until(Duration::from_secs(10), Duration::from_millis(20), || {
                platform::exists(&platform::daemon_endpoint(self.cache()))
                    && self.cache().join("state/daemon.json").exists()
            }),
            "socket and daemon state must appear"
        );
    }

    fn index(&self) {
        let output = self.cmd().arg("index").output().expect("run index");
        assert!(output.status.success(), "index failed: {output:?}");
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

/// A synchronous probe can finish after its deadline. Only its completion
/// time can establish that a successful response met the budget.
fn wait_until(budget: Duration, interval: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + budget;
    while Instant::now() < deadline {
        let ready = condition();
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        if ready {
            return true;
        }
        std::thread::sleep(interval.min(deadline - now));
    }
    false
}

fn config_busy(err: &Error) -> bool {
    matches!(err, Error::Admission { message } if message == CONFIG_BUSY)
}

fn bind(client: &mut Client, root: &Path) {
    let mut last_error = None;
    let bound = wait_until(RETRY_BUDGET, RETRY_INTERVAL, || {
        match client.handshake(root) {
            Ok(()) => true,
            Err(err) if config_busy(&err) => {
                last_error = Some(err);
                false
            }
            Err(err) => panic!("bind session: {err}"),
        }
    });
    assert!(
        bound,
        "bind retry budget exhausted; last refusal: {last_error:?}"
    );
}

/// Persisted job failures carry the same displayed error as the owning IPC
/// call. The soak only creates and rewrites files, never removes or moves them.
fn index_contention(error: &str) -> bool {
    if let Some(message) = error.strip_prefix("admission refused: ") {
        return matches!(
            message,
            CONFIG_BUSY
                | "project sync is starting or retiring; retry sync"
                | "source survey acquired new documents before publication"
                | "source path changed before generation publication"
                | "source content changed before generation publication"
        );
    }
    let Some(message) = error.strip_prefix("project error: ") else {
        return false;
    };
    let reason = message
        .split_once(" (hint: ")
        .map_or(message, |(reason, _)| reason);
    matches!(
        reason,
        "another writer holds the project preparation lease"
            | "another writer holds the project sync slot"
            | "project files changed during index verification"
    ) || (reason.starts_with("another writer holds ") && reason.ends_with(".writer.lock"))
}

/// Follow a joined job to its terminal state on the same deadline. A watcher
/// making the revision visible must not hide a failed indexing job.
fn index_with_retry(client: &mut Client, root: &Path) {
    let mut job_id = None;
    let mut last_response = None;
    let done = wait_until(RETRY_BUDGET, RETRY_INTERVAL, || {
        let response = match job_id {
            Some(id) => client.call_tool("sync_status", json!({ "job_id": id })),
            None => client.call_tool(
                "index_project",
                json!({ "path": root.to_str().expect("utf8") }),
            ),
        };
        match &response {
            Ok(job) => match job["state"].as_str() {
                Some("done") => return true,
                Some("queued" | "running") => {
                    job_id = Some(job["job_id"].as_i64().expect("active job id"));
                }
                Some("error") if job["stats"]["error"].as_str().is_some_and(index_contention) => {
                    job_id = None;
                }
                _ => panic!("index_project: unexpected job: {job}"),
            },
            Err(err) if job_id.is_none() && index_contention(&err.to_string()) => {}
            Err(err) => panic!("index_project or sync_status failed: {err}"),
        }
        last_response = Some(response);
        false
    });
    assert!(
        done,
        "index retry budget exhausted; last pending response: {last_response:?}"
    );
}

/// Successful hits, or `None` while indexing/pending/rebuild state explicitly
/// refuses a coherent read. No refusal stands in for a successful empty result.
fn search_paths(client: &mut Client, query: &str) -> Option<Vec<String>> {
    match client.call_tool("search_docs", json!({ "query": query })) {
        Ok(hits) => Some(
            hits.as_array()
                .expect("hits")
                .iter()
                .filter_map(|hit| hit["path"].as_str().map(str::to_owned))
                .collect(),
        ),
        Err(err) if search_visibility::temporarily_unavailable(&err) || config_busy(&err) => None,
        Err(err) => panic!("search_docs failed: {err}"),
    }
}

fn wait_for_marker(client: &mut Client, marker: &str, path: &str, budget: Duration) -> bool {
    wait_until(budget, RETRY_INTERVAL, || {
        search_paths(client, marker).is_some_and(|hits| hits.iter().any(|hit| hit == path))
    })
}

/// A panic in any participant stops the other loops at their next revision.
/// Scoped threads finish their current bounded operation before fixture teardown.
struct StopOnPanic<'a>(&'a AtomicBool);

impl Drop for StopOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.store(true, Ordering::Relaxed);
        }
    }
}

fn run_agent(env: &Env, agent: usize, deadline: Instant, stopped: &AtomicBool) -> usize {
    let _stop = StopOnPanic(stopped);
    let root = env.root();
    let mut client = env.client();
    bind(&mut client, root);
    let mut written = 0_usize;
    while Instant::now() < deadline && !stopped.load(Ordering::Relaxed) {
        let slot = written % NOTE_SLOTS;
        let rel = format!("agent{agent}/note-{slot}.md");
        let marker = format!("soakmarker{agent}x{written}");
        write_file(
            root,
            &rel,
            format!("# Note {slot} revision {written}\n\n{marker} soakwidget prose.\n").as_bytes(),
        );
        index_with_retry(&mut client, root);
        assert!(
            wait_for_marker(&mut client, &marker, &rel, Duration::from_secs(20)),
            "agent {agent}: {rel} never became searchable"
        );
        written += 1;
        std::thread::sleep(Duration::from_millis(5));
    }
    written
}

fn run_watcher(env: &Env, deadline: Instant, stopped: &AtomicBool) -> usize {
    let _stop = StopOnPanic(stopped);
    let mut watcher_client = env.client();
    bind(&mut watcher_client, env.root());
    let mut revision = 0_usize;
    while Instant::now() < deadline && !stopped.load(Ordering::Relaxed) {
        revision += 1;
        let marker = format!("watchmark{revision}");
        write_file(
            env.root(),
            "watch.md",
            format!("# Watch\n\n{marker} soakwidget.\n").as_bytes(),
        );
        assert!(
            wait_for_marker(&mut watcher_client, &marker, "watch.md", FRESHNESS_BUDGET),
            "watcher revision {revision} missed the 5s budget"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
    revision
}

fn run_soak(soak: Duration) {
    let mut env = Env::new();
    env.start_daemon();
    env.index();

    let baseline = {
        let mut client = env.client();
        client.handshake_registry().expect("hello");
        let status = client.call_tool("status", json!({})).expect("status");
        assert_eq!(status["schema_version"], 5, "exercise the v5 catalog");
        (
            status["fd_count"].as_u64().expect("fds"),
            status["threads"].as_u64().expect("threads"),
        )
    };

    let deadline = Instant::now() + soak;
    let stopped = AtomicBool::new(false);
    let written = std::thread::scope(|scope| {
        let agents: Vec<_> = (0..AGENTS)
            .map(|agent| {
                let env = &env;
                let stopped = &stopped;
                scope.spawn(move || run_agent(env, agent, deadline, stopped))
            })
            .collect();
        let revision = run_watcher(&env, deadline, &stopped);
        let written: Vec<_> = agents
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|err| std::panic::resume_unwind(err))
            })
            .collect();
        assert!(revision > 0, "watcher must do work");
        assert!(
            written.iter().all(|count| *count > 0),
            "every agent must do work: {written:?}"
        );
        eprintln!("searchable revisions: agents {written:?}, watcher {revision}");
        written
    });

    final_consistency(&env, &written);
    watcher_only_freshness(&env);
    settle_growth(&env, baseline);
    verify_restart(&mut env, &written);
}

/// After all writers stop: every markdown file is registered and the last
/// markers of every agent are searchable.
fn final_consistency(env: &Env, written: &[usize]) {
    let mut client = env.client();
    bind(&mut client, env.root());
    index_with_retry(&mut client, env.root());
    let mut indexed = 0_usize;
    let mut cursor: Option<String> = None;
    loop {
        let args = match &cursor {
            Some(cursor) => json!({ "limit": 500, "cursor": cursor }),
            None => json!({ "limit": 500 }),
        };
        let listed = client.call_tool("list_docs", args).expect("list");
        indexed += listed["docs"].as_array().expect("docs").len();
        cursor = listed["next_cursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(
        indexed,
        count_markdown(env.root()),
        "docs rows must match markdown files"
    );
    for (agent, count) in written.iter().enumerate() {
        let revision = count - 1;
        assert!(
            wait_for_marker(
                &mut client,
                &format!("soakmarker{agent}x{revision}"),
                &format!("agent{agent}/note-{}.md", revision % NOTE_SLOTS),
                Duration::from_secs(20)
            ),
            "agent {agent}: final marker missing"
        );
    }
}

/// Watcher-only freshness once every agent stopped: an edit must become
/// searchable without any full index (NFR-4).
fn watcher_only_freshness(env: &Env) {
    let mut client = env.client();
    bind(&mut client, env.root());
    let marker = "watcheronlymarker";
    write_file(
        env.root(),
        "watch.md",
        format!("# Watch\n\n{marker} soakwidget.\n").as_bytes(),
    );
    assert!(
        wait_for_marker(&mut client, marker, "watch.md", Duration::from_secs(10)),
        "watcher must index an edit without any full index"
    );
}

/// Session cleanup is asynchronous (NFR-9: reaped within ~2 s), so let the
/// daemon settle after every client is gone before checking for growth.
fn settle_growth(env: &Env, baseline: (u64, u64)) {
    let mut admin = env.client();
    admin.handshake_registry().expect("hello");
    let mut last_counts = None;
    let settled = wait_until(Duration::from_secs(10), RETRY_INTERVAL, || {
        let status = admin.call_tool("status", json!({})).expect("status");
        let fds = status["fd_count"].as_u64().expect("fds");
        let threads = status["threads"].as_u64().expect("threads");
        last_counts = Some((fds, threads));
        fds <= baseline.0 + 8 && threads <= baseline.1 + 16
    });
    assert!(
        settled,
        "daemon did not settle: baseline {baseline:?}, last fd/thread counts {last_counts:?}"
    );
}

/// Crash-safety: integrity check on the stopped registry, then a restart that
/// still answers from the same index.
fn verify_restart(env: &mut Env, written: &[usize]) {
    stop_daemon(env.cache()).expect("stop daemon");
    assert!(
        !env.cache().join("logs/conflicts.ndjson").exists(),
        "same-build soak must not record admission conflicts (SC-5)"
    );
    let conn = rusqlite::Connection::open(env.cache().join(DB_FILE)).expect("registry db");
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .expect("integrity");
    assert_eq!(integrity, "ok", "registry must not be corrupted");
    drop(conn);

    env.start_daemon();
    let mut restarted = env.client();
    bind(&mut restarted, env.root());
    let agent = AGENTS - 1;
    let revision = written[agent] - 1;
    assert!(
        wait_for_marker(
            &mut restarted,
            &format!("soakmarker{agent}x{revision}"),
            &format!("agent{agent}/note-{}.md", revision % NOTE_SLOTS),
            Duration::from_secs(20)
        ),
        "data must survive a daemon restart"
    );
    let pid = daemon_pid(env.cache()).expect("pid");
    assert!(pid > 0, "restarted daemon has a pid");
}

fn count_markdown(root: &Path) -> usize {
    let mut count = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|ext| ext == "md") {
                count += 1;
            }
        }
    }
    count
}

#[test]
fn polling_rejects_a_late_success_and_skips_expired_attempts() {
    let budget = Duration::from_millis(25);
    assert!(!wait_until(budget, RETRY_INTERVAL, || {
        std::thread::sleep(budget);
        true
    }));
    assert!(!wait_until(Duration::ZERO, RETRY_INTERVAL, || panic!(
        "expired attempt started"
    )));
}

#[test]
fn index_refusals_distinguish_edits_from_integrity_or_admission_failures() {
    assert!(index_contention(
        "admission refused: source content changed before generation publication"
    ));
    for fatal in [
        "admission refused: prepared file sizes changed before publication",
        "admission refused: source survey lost documents before publication",
        "admission refused: daemon is shutting down",
        "internal error: source content changed before generation publication",
        "project error: another writer holds unexpected resources",
    ] {
        assert!(!index_contention(fatal), "unexpectedly retryable: {fatal}");
    }
}

#[test]
#[ignore = "soak runs weekly (SOAK_SECS=3600) or locally with SOAK_SECS=<seconds>"]
fn three_agents_one_daemon_no_corruption() {
    let soak_secs = std::env::var("SOAK_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_SOAK_SECS);
    run_soak(Duration::from_secs(soak_secs));
}
