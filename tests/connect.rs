//! CLI coverage for `docsbase connect` under `--features hybrid-local` (and
//! `hybrid-remote` for the openrouter arm). Network paths are exercised only
//! via fake sources in the unit tests; here we assert wiring and status
//! output.

#![cfg(feature = "hybrid-local")]

use assert_cmd::Command;
use tempfile::TempDir;

struct Env {
    cache: TempDir,
    config: TempDir,
    data: TempDir,
}

impl Env {
    fn new() -> Self {
        Self {
            cache: TempDir::new().expect("cache"),
            config: TempDir::new().expect("config"),
            data: TempDir::new().expect("data"),
        }
    }

    fn cmd(&self) -> Command {
        let mut cmd = assert_cmd::cargo::cargo_bin_cmd!("docsbase");
        cmd.env("DOCSBASE_CACHE_DIR", self.cache.path());
        cmd.env("DOCSBASE_CONFIG_DIR", self.config.path());
        cmd.env("DOCSBASE_DATA_DIR", self.data.path());
        // Host-independent (round-7 C2): the env override outranks every
        // other resolution source.
        cmd.env_remove("ORT_DYLIB_PATH");
        cmd
    }
}

#[test]
fn connect_without_provider_prints_status_table() {
    let env = Env::new();
    let output = env
        .cmd()
        .args(["connect"])
        .assert()
        .success()
        .get_output()
        .clone();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("provider"), "header: {stdout}");
    assert!(stdout.contains("fastembed"), "fastembed row: {stdout}");
    assert!(stdout.contains("openrouter"), "openrouter row: {stdout}");
    assert!(
        stdout.contains("Unknown"),
        "fresh providers are Unknown: {stdout}"
    );
}

#[test]
fn connect_fastembed_uses_configured_archive_cap_before_opening_the_runtime_root() {
    let env = Env::new();
    let global = env.config.path().join("config.toml");
    let text = "config_version = 2
[provisioning.runtime]
max_archive_bytes = 1
";
    std::fs::write(&global, text).unwrap();
    let output = env
        .cmd()
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env_remove("NO_PROXY")
        .args(["connect", "fastembed"])
        .assert()
        .failure()
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("exceeds the cap of 1 bytes"), "{stderr}");
    assert!(!env.data.path().join("runtimes").exists());
    assert_eq!(std::fs::read_to_string(global).unwrap(), text);
}

#[test]
fn connect_fastembed_rejects_local_flag_shape() {
    // `--local` is rejected (FR-4): clap has no such flag, so an unknown
    // argument fails.
    let env = Env::new();
    env.cmd()
        .args(["connect", "fastembed", "--local"])
        .assert()
        .failure();
}

#[test]
fn connect_fastembed_check_reports_missing_without_download() {
    let env = Env::new();
    let output = env
        .cmd()
        .args(["connect", "fastembed", "--check"])
        .assert()
        .success()
        .get_output()
        .clone();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("not installed"), "{stdout}");
}

#[test]
fn connect_fastembed_check_and_force_are_mutually_exclusive() {
    // Round-2 U4: `--check --force` must error, not silently install.
    let env = Env::new();
    let output = env
        .cmd()
        .args(["connect", "fastembed", "--check", "--force"])
        .assert()
        .failure()
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("mutually exclusive"), "{stderr}");
    // Nothing was installed/downloaded and no runtime dir appears.
    assert!(
        !env.data.path().join("runtimes").exists(),
        "no install happened"
    );
}

#[test]
fn connect_fastembed_check_with_vanished_runtime_path_is_broken_not_internal() {
    // C8: a dangling recorded runtime_path must be reported as Broken state
    // (exit 0), never an internal stat error.
    let env = Env::new();
    std::fs::write(
        env.config.path().join("config.toml"),
        "[providers.fastembed]\nenabled = true\nruntime = \"1.24.4\"\nruntime_path = \"/nonexistent/libonnxruntime.so\"\n",
    )
    .expect("global config");
    let output = env
        .cmd()
        .args(["connect", "fastembed", "--check"])
        .assert()
        .success()
        .get_output()
        .clone();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("is missing"), "{stdout}");
    assert!(!stderr.contains("internal error"), "{stderr}");
}

#[test]
fn connect_fastembed_noop_does_not_ask_for_a_restart() {
    // FR-13 / round-7 C5: the daemon-restart note must appear only when this
    // run actually (re)installed the runtime. Seeding the data-dir install
    // makes `runtime::install` take its fast path (no download), so the CLI
    // must stay quiet about restarting.
    use docsbase_memory::hybrid::runtime::{ORT_VERSION, platform_target};

    let env = Env::new();
    let target = platform_target().expect("supported target");
    // `<data>/runtimes/onnxruntime/<version>/<triple>/<library>`: built from
    // the env tempdir because `library_path()` resolves against THIS
    // process's DOCSBASE_DATA_DIR, not the child's.
    let name = std::path::Path::new(target.library_path)
        .file_name()
        .expect("library file name");
    let install_dir = env
        .data
        .path()
        .join("runtimes")
        .join("onnxruntime")
        .join(ORT_VERSION)
        .join(target.triple);
    std::fs::create_dir_all(&install_dir).expect("install dir");
    std::fs::write(install_dir.join(name), b"fake-runtime").expect("fake library");

    std::fs::write(
        env.config.path().join("config.toml"),
        "config_version = 2
[provisioning.runtime]
max_archive_bytes = 1
headroom_bytes = 9223372036854775807
",
    )
    .unwrap();
    let output = env
        .cmd()
        .args(["connect", "fastembed"])
        .assert()
        .success()
        .get_output()
        .clone();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("installed:"),
        "reports the install: {stdout}"
    );
    assert!(
        !stdout.contains("restart a running detached daemon"),
        "no restart note on a no-op connect: {stdout}"
    );
}

#[test]
fn connect_check_prints_the_same_columns_for_every_provider() {
    // AC-3: the status table and `connect <p> --check` render the same
    // provider/state/version/path/reason columns, so providers are comparable
    // line by line. `openrouter --check` also probes the network, so the row
    // shape is asserted through the status table for both and through
    // `fastembed --check` (which stays offline).
    let env = Env::new();
    let output = env
        .cmd()
        .args(["connect"])
        .assert()
        .success()
        .get_output()
        .clone();
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    for provider in ["fastembed", "openrouter"] {
        let row = stdout
            .lines()
            .find(|line| line.starts_with(provider))
            .unwrap_or_else(|| panic!("no {provider} row in: {stdout}"));
        assert_eq!(
            row.split('\t').count(),
            5,
            "provider/state/version/path/reason: {row}"
        );
    }

    let check = env
        .cmd()
        .args(["connect", "fastembed", "--check"])
        .assert()
        .success()
        .get_output()
        .clone();
    let check_out = String::from_utf8_lossy(&check.stdout).into_owned();
    let row = check_out
        .lines()
        .find(|line| line.starts_with("fastembed\t"))
        .unwrap_or_else(|| panic!("no fastembed row in: {check_out}"));
    assert_eq!(row.split('\t').count(), 5, "{row}");
}

#[test]
fn unsupported_provider_name_is_an_admission() {
    let env = Env::new();
    env.cmd()
        .args(["connect", "no-such-provider"])
        .assert()
        .failure();
}

#[test]
#[cfg(feature = "hybrid-remote")]
fn openrouter_invalid_key_fails_before_connect_can_write_config() {
    let env = Env::new();
    let output = env
        .cmd()
        .env("OPENROUTER_API_KEY", "private-test-key\n")
        .args(["connect", "openrouter"])
        .assert()
        .failure()
        .get_output()
        .clone();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("OPENROUTER_API_KEY") && stderr.contains("invalid"),
        "{stderr}"
    );
    assert!(!stderr.contains("private-test-key"));
    assert!(!String::from_utf8_lossy(&output.stdout).contains("private-test-key"));
    assert!(!env.config.path().join("config.toml").exists());
}

#[test]
fn contextual_chat_readiness_does_not_send_a_probe_or_print_credentials() {
    let env = Env::new();
    std::fs::write(env.config.path().join("config.toml"),"[providers.compatible.profiles.team]\nbase_url='https://service.example/v1'\ntool_models=['org/model']\n").unwrap();
    for key in [None, Some("synthetic-key\n"), Some("synthetic-key")] {
        let mut cmd = env.cmd();
        cmd.env_remove("DOCSBASE_CHAT_TEAM_API_KEY");
        if let Some(value) = key {
            cmd.env("DOCSBASE_CHAT_TEAM_API_KEY", value);
        }
        let out = cmd
            .args(["connect", "compatible", "--check"])
            .assert()
            .success()
            .get_output()
            .clone();
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(!text.contains("synthetic-key") && !text.contains("service.example"));
        assert!(
            text.contains(
                if key == Some("synthetic-key") && cfg!(feature = "hybrid-remote") {
                    "\tConnected\t"
                } else {
                    "\tNotConnected\t"
                }
            ),
            "{text}"
        );
    }
}
