//! Blocking clients owned by the test harness. Never edit the daemon's config.

use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use docsbase_memory::config::{
    Config, resolve::preview_sources, schema::SourceId, source::SourceLayer,
};
use docsbase_memory::ipc::{client::Client, settings::ClientSettings};
use docsbase_memory::platform::Transport;

use crate::wait;

// Resolve once in memory. The same policy covers reads, writes and Windows busy pipes.
pub(super) static SETTINGS: LazyLock<ClientSettings> = LazyLock::new(|| {
    let defaults = Config::default().client;
    let timeout = wait::watchdog(defaults.ipc_io_timeout());
    if timeout == defaults.ipc_io_timeout() {
        return defaults;
    }
    let source = SourceLayer::parse(
        SourceId::Global("test-client.toml".into()),
        &format!("[client]\nipc_io_timeout_ms = {}", timeout.as_millis()),
    )
    .expect("test client configuration");
    preview_sources(&source, None)
        .expect("resolve test client timeouts")
        .effective
        .settings()
        .client
});

pub fn connect(transport: &Transport, cache: &Path) -> Option<Client> {
    Client::try_connect_with_settings(transport, cache, *SETTINGS).expect("configure test client")
}

#[allow(dead_code)] // Some integration binaries need a single connection attempt.
#[track_caller]
pub fn wait_for_client(transport: &Transport, cache: &Path) -> Client {
    let mut client = None;
    wait::until(Duration::from_secs(2), || {
        client = connect(transport, cache);
        client.is_some()
    });
    client.unwrap_or_else(|| panic!("daemon not connectable in {}", cache.display()))
}
