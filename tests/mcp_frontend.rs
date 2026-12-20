use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

use docsbase_memory::ipc::protocol::{
    MAX_FRAME_BYTES, PROTOCOL_VERSION, Request, Response, SEARCH_CONTEXT_CAPABILITY, encode,
};
use docsbase_memory::platform;

#[path = "support/mcp_result.rs"]
mod mcp_result;
#[path = "support/transport.rs"]
mod test_transport;

struct Env {
    cache: TempDir,
    root: TempDir,
}

impl Env {
    fn new(files: &[(&str, &str)]) -> Self {
        let cache = TempDir::new().expect("cache");
        let root = TempDir::new().expect("root");
        for (rel, body) in files {
            write_file(root.path(), rel, body.as_bytes());
        }
        Self { cache, root }
    }

    fn cmd(&self, bin: &Path) -> Command {
        let mut command = Command::new(bin);
        command
            .env("DOCSBASE_CACHE_DIR", self.cache.path())
            .env("DOCSBASE_CONFIG_DIR", self.cache.path().join("config"))
            .current_dir(self.root.path());
        command
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = docsbase_memory::daemon::lifecycle::stop_daemon(self.cache.path());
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
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

/// Minimal daemon recording negotiation, binding and tool calls; stops on drop.
struct FakeDaemon {
    stop: Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
    cache: PathBuf,
}

impl FakeDaemon {
    fn start(cache: &Path, seen: Arc<Mutex<Vec<String>>>) -> Self {
        Self::with_config_mode(cache, seen, true)
    }

    fn with_config_mode(cache: &Path, seen: Arc<Mutex<Vec<String>>>, config_v2: bool) -> Self {
        use std::sync::atomic::Ordering;

        let endpoint = platform::daemon_endpoint(cache);
        fs::create_dir_all(cache.join("state")).expect("mkdir state");
        let transport = test_transport::TestTransport::new(8);
        let listener = platform::bind_blocking(&transport, &endpoint).expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let state = json!({
            "pid": std::process::id(),
            "socket": endpoint,
            "build_id": docsbase_memory::ipc::protocol::build_id(),
            "schema_version": docsbase_memory::store::migrations::SCHEMA_VERSION,
            "cache_root": cache,
        });
        fs::write(
            cache.join("state/daemon.json"),
            serde_json::to_vec(&state).expect("state json"),
        )
        .expect("write state");

        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            let _transport = transport;
            while !stop_flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok(stream) => serve_fake_connection(stream, &seen, &stop_flag, config_v2),
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            stop,
            handle: Some(handle),
            cache: cache.to_path_buf(),
        }
    }
}

impl Drop for FakeDaemon {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(self.cache.join("state/daemon.json"));
        let _ = platform::remove(&platform::daemon_endpoint(&self.cache));
    }
}

fn serve_fake_connection(
    stream: platform::BlockingStream,
    seen: &Arc<Mutex<Vec<String>>>,
    stop: &Arc<std::sync::atomic::AtomicBool>,
    config_v2: bool,
) {
    use std::sync::atomic::Ordering;

    // BSD/macOS accepted sockets inherit the listener's non-blocking flag;
    // clear it so blocking reads with a timeout work (Linux does not
    // inherit). A connection whose peer already shut it down is dead: macOS
    // rejects further socket options on shut-down sockets (XNU sosetoptlock
    // returns EINVAL), so drop it instead of failing the whole fake.
    #[cfg(unix)]
    let _ = stream.set_nonblocking(false);
    if stream
        .set_read_timeout(Some(Duration::from_millis(50)))
        .is_err()
    {
        return;
    }
    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
    let mut writer = stream;
    loop {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => break,
        }
        let request: Request = serde_json::from_str(line.trim()).expect("parse request");
        let response = match request {
            Request::Hello { .. } => {
                seen.lock().expect("lock").push("hello".to_owned());
                Response::Hello {
                    protocol_version: PROTOCOL_VERSION,
                    build_id: docsbase_memory::ipc::protocol::build_id(),
                    schema_version: 1,
                    capabilities: std::iter::once(SEARCH_CONTEXT_CAPABILITY)
                        .chain(config_v2.then_some("active-config-v2"))
                        .map(str::to_owned)
                        .collect(),
                }
            }
            Request::RegisterSession { .. }
            | Request::RegisterUnbound { .. }
            | Request::BindReadOnly { .. } => {
                seen.lock().expect("lock").push("bind".to_owned());
                Response::ToolResult { value: Value::Null }
            }
            Request::CallTool { name, .. } if name == "search_docs" => Response::Error {
                code: -32011,
                message: "fake daemon expects scoped search".to_owned(),
                instruction: None,
            },
            Request::CallTool { name, .. } => {
                seen.lock().expect("lock").push(name.clone());
                Response::ToolResult {
                    value: json!({ "routed_tool": name }),
                }
            }
            Request::InspectProjectConfig { .. } | Request::ApplyProjectConfig { .. } => {
                panic!("unexpected live configuration request")
            }
            Request::StopDaemon => {
                stop.store(true, Ordering::SeqCst);
                Response::ToolResult { value: Value::Null }
            }
            Request::Search { .. } => {
                seen.lock().expect("lock").push("search_docs".to_owned());
                Response::ToolResult {
                    value: json!({"routed_tool":"search_docs"}),
                }
            }
        };
        writer
            .write_all(&encode(&response).expect("encode"))
            .expect("write");
        writer.flush().expect("flush");
    }
}

struct Mcp {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<std::process::ChildStdout>,
    lines: Vec<String>,
}

impl Mcp {
    fn start(env: &Env) -> Self {
        let mut child = env
            .cmd(&daemon_bin())
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn mcp");
        let stdin = child.stdin.take().expect("stdin");
        let stdout = BufReader::new(child.stdout.take().expect("stdout"));
        Self {
            child,
            stdin,
            stdout,
            lines: Vec::new(),
        }
    }

    fn request(&mut self, message: &Value) -> Value {
        writeln!(self.stdin, "{message}").expect("write");
        self.stdin.flush().expect("flush");
        let mut line = String::new();
        let read = self.stdout.read_line(&mut line).expect("read response");
        assert!(read > 0, "server closed stdout");
        self.lines.push(line.clone());
        serde_json::from_str(&line).expect("json-rpc line")
    }

    fn notify(&mut self, message: &Value) {
        writeln!(self.stdin, "{message}").expect("write");
        self.stdin.flush().expect("flush");
    }

    fn initialize(&mut self) {
        self.initialize_version("2025-06-18");
    }

    fn initialize_version(&mut self, version: &str) {
        let response = self.request(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": version,
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "0" }
            }
        }));
        assert_eq!(response["result"]["protocolVersion"], version, "{response}");
        assert_eq!(
            response["result"]["serverInfo"]["name"],
            "docsbase-memory-mcp"
        );
        self.notify(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const DOC: &str = "# Guide\n\ninstaller prose about widgets.\n";

#[test]
fn cancellation_before_initialize_keeps_the_stdio_session_open() {
    let env = Env::new(&[]);
    let mut mcp = Mcp::start(&env);
    mcp.notify(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": { "requestId": 99 }
    }));
    mcp.initialize();
    let reply = mcp.request(&json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" }));
    assert_eq!(reply["id"], 2, "{reply}");
    assert_eq!(reply["result"], json!({}), "{reply}");
}

#[test]
fn search_output_matches_the_mcp_version() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    let indexed = env.cmd(&daemon_bin()).arg("index").output().expect("index");
    assert!(indexed.status.success(), "{indexed:?}");

    let mut expected = None;
    for version in ["2025-06-18", "2025-11-25", "2026-07-28"] {
        let mut mcp = Mcp::start(&env);
        let mut params = json!({"name":"search_docs"});
        if version == "2026-07-28" {
            // This lifecycle carries the version on every request, without initialize.
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": version,
                "io.modelcontextprotocol/clientInfo": {"name":"test","version":"0"},
                "io.modelcontextprotocol/clientCapabilities": {}
            });
        } else {
            mcp.initialize_version(version);
        }
        let mut search = |id: u64, args: Value| {
            params["arguments"] = args;
            mcp.request(&json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":params}))
        };
        for (id, query) in [(2, "widgets"), (3, "unmatchedwordxyz")] {
            let reply = search(id, json!({"query":query}));
            let hits = if version == "2026-07-28" {
                let text = mcp_result::success_text(&reply);
                let hits: Vec<Value> = serde_json::from_str(text).expect("hits");
                assert_eq!(
                    reply["result"]["structuredContent"].as_array(),
                    Some(&hits),
                    "{reply}"
                );
                hits
            } else {
                mcp_result::legacy_array(&reply)
            };
            if query == "widgets" {
                assert_eq!(hits[0]["path"], "docs/a.md");
                if let Some(expected) = &expected {
                    assert_eq!(&hits, expected, "{version}");
                } else {
                    expected = Some(hits);
                }
            } else {
                assert!(hits.is_empty(), "{reply}");
            }
        }

        let explained = search(4, json!({"query":"widgets","explain":true}));
        let text = mcp_result::success_text(&explained);
        let object: Value = serde_json::from_str(text).expect("explained search");
        assert_eq!(explained["result"]["structuredContent"], object);
        assert_eq!(object["hits"][0]["path"], "docs/a.md");
        assert!(object["meta"].is_object());

        // Re-parsing this small score can change its last digit in a lean
        // build. The response must still contain exactly one JSON text block.
        let boosted = search(5, json!({"query":"text:widgets^0.0000001"}));
        let text = mcp_result::success_text(&boosted);
        let hits: Vec<Value> = serde_json::from_str(text).expect("boosted hits");
        assert_eq!(hits[0]["path"], "docs/a.md");
    }
}

#[test]
fn initialize_and_list_tools() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    env.cmd(&daemon_bin())
        .args(["index"])
        .output()
        .expect("index ok");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let _daemon = FakeDaemon::start(env.cache.path(), Arc::clone(&seen));

    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let response = mcp.request(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    }));
    let tools = response["result"]["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), 11, "catalogue must expose exactly 11 tools");
    for tool in tools {
        let schema = tool["inputSchema"].as_object().expect("inputSchema");
        assert!(!schema.is_empty(), "empty schema for {tool:?}");
    }
    let search = tools
        .iter()
        .find(|tool| tool["name"] == "search_docs")
        .expect("search tool");
    let mode = &search["inputSchema"]["properties"]["query_mode"];
    assert_eq!(mode["default"], "syntax");
    // These exact constraints admit only the supported values, including null;
    // leaving query_mode out of required also admits the compatibility default.
    assert_eq!(mode["type"], json!(["string", "null"]));
    assert_eq!(mode["enum"], json!(["syntax", "literal", null]));
    assert_eq!(search["inputSchema"]["required"], json!(["query"]));
    assert_eq!(
        search["inputSchema"]["properties"]["chunk_ref"]["type"],
        json!(["boolean", "null"])
    );
    let pinned_read = tools
        .iter()
        .find(|tool| tool["name"] == "read_neighbors_at")
        .unwrap();
    assert_eq!(pinned_read["inputSchema"]["required"], json!(["chunk_ref"]));
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    for expected in [
        "search_docs",
        "get_doc",
        "read_neighbors",
        "read_neighbors_at",
        "list_docs",
        "list_projects",
        "index_project",
        "sync_start",
        "sync_status",
        "status",
    ] {
        assert!(names.contains(&expected), "missing {expected}: {names:?}");
    }
}

#[test]
fn mcp_refuses_a_legacy_peer_when_missing_config_selects_v2() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let _daemon = FakeDaemon::with_config_mode(env.cache.path(), Arc::clone(&seen), false);
    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let response = mcp.request(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "status", "arguments": {} }
    }));
    assert_eq!(response["result"]["isError"], true, "{response}");
    assert!(
        response
            .to_string()
            .contains("daemon is using a different config version"),
        "{response}"
    );
    assert_eq!(*seen.lock().unwrap(), ["hello"]);
}

#[test]
fn mcp_rechecks_the_config_version_after_reconnect() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let daemon = FakeDaemon::start(env.cache.path(), Arc::clone(&seen));
    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let request = |id| {
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": "status", "arguments": {} }
        })
    };
    let response = mcp.request(&request(2));
    assert_eq!(response["result"]["isError"], false, "{response}");
    assert_eq!(*seen.lock().unwrap(), ["hello", "bind", "status"]);
    drop(daemon);

    let next_seen = Arc::new(Mutex::new(Vec::new()));
    let _legacy = FakeDaemon::with_config_mode(env.cache.path(), Arc::clone(&next_seen), false);
    let response = mcp.request(&request(3));
    assert_eq!(response["result"]["isError"], true, "{response}");
    assert!(
        response
            .to_string()
            .contains("daemon is using a different config version"),
        "{response}"
    );
    assert_eq!(*next_seen.lock().unwrap(), ["hello"]);
}

#[test]
fn search_proxied_to_daemon() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    env.cmd(&daemon_bin())
        .args(["index"])
        .output()
        .expect("index ok");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let _daemon = FakeDaemon::start(env.cache.path(), Arc::clone(&seen));

    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let response = mcp.request(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "search_docs", "arguments": { "query": "widgets" } }
    }));
    assert_eq!(
        response["result"]["structuredContent"]["routed_tool"],
        "search_docs"
    );
    assert_eq!(response["result"]["isError"], false);
    assert!(
        wait_until(Duration::from_secs(2), || seen
            .lock()
            .expect("lock")
            .iter()
            .any(|name| name == "search_docs")),
        "daemon must receive the proxied call"
    );
}

#[test]
fn stdout_has_no_logs() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    env.cmd(&daemon_bin())
        .args(["index"])
        .output()
        .expect("index ok");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let _daemon = FakeDaemon::start(env.cache.path(), Arc::clone(&seen));

    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let _ = mcp.request(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "status", "arguments": {} }
    }));
    for line in &mcp.lines {
        let parsed: Value = serde_json::from_str(line).expect("stdout line must be JSON-RPC");
        assert_eq!(parsed["jsonrpc"], "2.0");
    }
    assert!(!mcp.lines.is_empty(), "protocol responses observed");
}

#[test]
fn unknown_tool_not_proxied() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let _daemon = FakeDaemon::start(env.cache.path(), Arc::clone(&seen));

    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let response = mcp.request(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "delete_everything", "arguments": {} }
    }));
    assert_eq!(response["result"]["isError"], true);
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("text");
    assert!(text.contains("unknown tool"), "{text}");
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        seen.lock().expect("lock").is_empty(),
        "unknown tools must never reach the daemon (I8)"
    );
}

#[test]
fn recovers_after_daemon_stop() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    env.cmd(&daemon_bin())
        .args(["index"])
        .output()
        .expect("index ok");
    let mut daemon = env
        .cmd(&daemon_bin())
        .args(["serve", "--detached", "--grace-ms", "2000"])
        .spawn()
        .expect("spawn daemon");
    assert!(
        wait_until(Duration::from_secs(10), || platform::exists(
            &platform::daemon_endpoint(env.cache.path())
        )),
        "socket must appear"
    );

    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let ok = mcp.request(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "status", "arguments": {} }
    }));
    assert_eq!(ok["result"]["isError"], false, "{ok}");

    let stop = env
        .cmd(&daemon_bin())
        .args(["daemon", "stop"])
        .output()
        .expect("stop daemon");
    assert!(stop.status.success(), "{stop:?}");
    let _ = daemon.kill();
    let _ = daemon.wait();

    let recovered = mcp.request(&json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": { "name": "status", "arguments": {} }
    }));
    assert_eq!(
        recovered["result"]["isError"], false,
        "frontend must revive the daemon: {recovered}"
    );
    assert_eq!(recovered["result"]["structuredContent"]["sessions"], 1);
}

#[test]
fn unregistered_project_hint() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    let mut daemon = env
        .cmd(&daemon_bin())
        .args(["serve", "--detached", "--grace-ms", "3000"])
        .spawn()
        .expect("spawn daemon");
    assert!(
        wait_until(Duration::from_secs(10), || platform::exists(
            &platform::daemon_endpoint(env.cache.path())
        )),
        "socket must appear"
    );

    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let response = mcp.request(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "search_docs", "arguments": { "query": "widgets" } }
    }));
    assert_eq!(response["result"]["isError"], true);
    let text = response["result"]["content"][0]["text"]
        .as_str()
        .expect("text");
    assert!(
        text.contains("index_project") || text.contains("docsbase index"),
        "{text}"
    );

    let _ = daemon.kill();
    let _ = daemon.wait();
}

#[test]
fn frontend_rejects_oversized_frame() {
    let env = Env::new(&[("docs/a.md", "# A\n")]);
    let mut mcp = Mcp::start(&env);
    let chunk = vec![b'x'; 64 * 1024];
    let mut remaining = MAX_FRAME_BYTES + 64;
    while remaining > 0 {
        let take = remaining.min(chunk.len());
        if mcp.stdin.write_all(&chunk[..take]).is_err() {
            break;
        }
        remaining -= take;
    }
    let _ = mcp.stdin.flush();

    let deadline = Instant::now() + Duration::from_secs(10);
    let mut exited = false;
    while Instant::now() < deadline {
        if mcp.child.try_wait().expect("try_wait").is_some() {
            exited = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(exited, "frontend must exit on an oversized frame");
}

#[test]
fn query_mode_defaults_and_invalid_values_through_real_mcp() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    let indexed = env
        .cmd(&daemon_bin())
        .args(["index"])
        .output()
        .expect("index");
    assert!(indexed.status.success(), "{indexed:?}");
    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let mut expected = None;
    for (id, args) in [
        json!({"query":"widgets"}),
        json!({"query":"widgets","query_mode":null}),
        json!({"query":"widgets","query_mode":"syntax"}),
    ]
    .into_iter()
    .enumerate()
    {
        let response = mcp.request(&json!({
            "jsonrpc":"2.0","id":id + 2,"method":"tools/call",
            "params":{"name":"search_docs","arguments":args}
        }));
        let hits = mcp_result::legacy_array(&response);
        assert!(
            hits.iter().any(|hit| hit["path"] == "docs/a.md"),
            "{response}"
        );
        if let Some(expected) = &expected {
            assert_eq!(&hits, expected, "omitted/null/explicit Syntax must agree");
        } else {
            expected = Some(hits);
        }
    }
    for (id, mode) in [
        json!("auto"),
        json!("Syntax"),
        json!(""),
        json!("unsupported".repeat(1024)),
        json!(true),
        json!(42),
        json!([]),
        json!({}),
    ]
    .into_iter()
    .enumerate()
    {
        let response = mcp.request(&json!({
            "jsonrpc":"2.0","id":id + 5,"method":"tools/call",
            "params":{"name":"search_docs","arguments":{"query":"widgets","query_mode":mode}}
        }));
        assert_eq!(response["result"]["isError"], true, "{response}");
        assert_eq!(
            response["result"]["structuredContent"]["code"], -32011,
            "{response}"
        );
        assert_eq!(
            response["result"]["structuredContent"]["message"],
            "search_docs: query_mode must be syntax or literal",
            "{response}"
        );
    }
}

#[test]
fn literal_query_reaches_the_real_daemon_through_mcp() {
    let env = Env::new(&[("claim.md", "# Claim\n\nCrohn's disease: alpha (+)\n")]);
    let indexed = env
        .cmd(&daemon_bin())
        .args(["index"])
        .output()
        .expect("index");
    assert!(indexed.status.success(), "{indexed:?}");
    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let response = mcp.request(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search_docs","arguments":{"query":"Crohn's disease: alpha (+)","query_mode":"literal"}}}));
    assert!(
        mcp_result::legacy_array(&response)
            .iter()
            .any(|hit| hit["path"] == "claim.md"),
        "{response}"
    );
    let cli = env
        .cmd(&daemon_bin())
        .args([
            "search",
            "Crohn's disease: alpha (+)",
            "--query-mode",
            "literal",
        ])
        .output()
        .expect("daemon CLI search");
    assert!(cli.status.success(), "{cli:?}");
    let cli_hits: Value = serde_json::from_slice(&cli.stdout).expect("CLI hits");
    assert!(
        cli_hits
            .as_array()
            .expect("array")
            .iter()
            .any(|hit| hit["path"] == "claim.md")
    );
    let syntax = mcp.request(&json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search_docs","arguments":{"query":"Crohn's disease: alpha (+)","query_mode":"syntax"}}}));
    assert_eq!(syntax["result"]["isError"], true, "{syntax}");
}

#[test]
fn literal_mcp_refuses_an_old_scoped_daemon_without_replaying_search() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    let indexed = env
        .cmd(&daemon_bin())
        .args(["index"])
        .output()
        .expect("index");
    assert!(indexed.status.success(), "{indexed:?}");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let _daemon = FakeDaemon::start(env.cache.path(), Arc::clone(&seen));
    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let response = mcp.request(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search_docs","arguments":{"query":"widgets","query_mode":"literal"}}}));
    assert_eq!(response["result"]["isError"], true, "{response}");
    assert_eq!(
        response["result"]["structuredContent"]["code"], -32011,
        "{response}"
    );
    let status = mcp.request(&json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"status","arguments":{}}}));
    assert_eq!(status["result"]["isError"], false, "{status}");
    assert!(
        !seen
            .lock()
            .expect("seen")
            .iter()
            .any(|name| name == "search_docs")
    );
}

#[test]
fn autostart_rejects_new_invalid_store_policy_before_creating_state() {
    let env = Env::new(&[]);
    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    write_file(
        env.cache.path(),
        "config/config.toml",
        b"config_version = 2\n[read_pool]\nmax_connections = 0\n",
    );
    let response = mcp.request(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"status","arguments":{}}}));
    assert_eq!(response["result"]["isError"], true, "{response}");
    assert!(!env.cache.path().join("state").exists(), "{response}");
    let message = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        message.contains("read_pool.max_connections must be > 0"),
        "{message}"
    );
}

#[test]
fn global_website_refuses_reader_autostart_before_cache_resources() {
    let env = Env::new(&[("docs/a.md", DOC)]);
    let config = env.cache.path().join("config");
    fs::create_dir_all(&config).unwrap();
    fs::write(
        config.join("config.toml"),
        format!(
            "[daemon]\nprofile={{mode='website',project_root={}}}\n",
            toml::Value::String(env.root.path().to_string_lossy().into_owned())
        ),
    )
    .unwrap();
    let mut mcp = Mcp::start(&env);
    mcp.initialize();
    let response = mcp.request(&json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"status","arguments":{}}}));
    assert_eq!(response["result"]["isError"], true, "{response}");
    let message = response["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        message.contains("foreground") && message.contains("serve"),
        "{message}"
    );
    for name in ["state", "registry.db", "projects", "logs", "vectors.db"] {
        assert!(
            !env.cache.path().join(name).exists(),
            "reader autostart created {name}"
        );
    }
}
