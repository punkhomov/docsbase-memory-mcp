//! `docsbase models use embed|rerank` — point one hybrid stage at an
//! explicit model (FR-8). Purpose-first: one subcommand per stage, one
//! model per invocation, options scoped to the purpose. Scope: project
//! `.docsbase.toml` by default (or `--local`); `--global` writes the
//! machine config and is required outside a project; `--path` overrides
//! the project root and cannot combine with `--global`. The model is always an
//! address (`<provider>/<model>`); there is no provider inference. The probe is
//! provider-owned (fastembed offline against the cached model, `OpenRouter`
//! single-shot). Unknown models, unsupported widths and unreachable providers
//! fail here — never later at index time.

use std::path::Path;
use std::path::PathBuf;

use clap::{Args, Subcommand};

use crate::config::source::{read_edit_document, render_edit_document};
use crate::error::Error;
use crate::hybrid::config::{
    DEFAULT_RERANK_WINDOW, MAX_RERANK_WINDOW, MIN_RERANK_WINDOW, PROVIDER_OPENROUTER,
};
use crate::hybrid::provider::{CatalogModel, ModelAddress, Provider, Task, providers};

/// Model management commands.
#[derive(Debug, Subcommand)]
pub enum ModelsCommand {
    /// Set an explicit embedding/rerank model for the current project.
    Use(UseArgs),
    /// Fetch a pinned local model revision (`hybrid-local`).
    #[cfg(feature = "hybrid-local")]
    Fetch(FetchArgs),
    /// List registry entries and their cache status (`hybrid-local`).
    #[cfg(feature = "hybrid-local")]
    List,
    /// Remove all cached revisions of a model (`hybrid-local`, FR-7).
    #[cfg(feature = "hybrid-local")]
    Remove(RemoveArgs),
}

/// Arguments for `models fetch` (FR-6).
#[cfg(feature = "hybrid-local")]
#[derive(Debug, Args)]
pub struct FetchArgs {
    /// Model address `<provider>/<model>` (only providers with a local cache).
    pub name: String,
    /// Re-download even when the cached revision verifies.
    #[arg(long)]
    pub force: bool,
}

/// Arguments for `models remove` (FR-7).
#[cfg(feature = "hybrid-local")]
#[derive(Debug, Args)]
pub struct RemoveArgs {
    /// Model address `<provider>/<model>` (only providers with a local cache).
    pub name: String,
    /// Delete even while a loaded instance holds the shared cache lock.
    #[arg(long)]
    pub force: bool,
}

/// Purpose-first model selection (FR-8): one stage per invocation, with
/// options scoped to the purpose. Shared flags are global so they parse
/// after the subcommand, e.g. `models use embed <model> --dry-run`.
#[derive(Debug, Args)]
pub struct UseArgs {
    #[command(subcommand)]
    pub purpose: UsePurpose,
    /// Validate and print the resulting config without probing or writing.
    #[arg(long, global = true)]
    pub dry_run: bool,
    /// Project directory (default: current directory).
    #[arg(long, global = true)]
    pub path: Option<PathBuf>,
    /// Write the global config (defaults for new projects) instead of the
    /// project file. Required outside a project.
    #[arg(long, global = true)]
    pub global: bool,
    /// Explicitly target the project file (default inside a project).
    #[arg(long, global = true)]
    pub local: bool,
}

/// One stage per invocation; setting both stages in one call is impossible
/// by CLI shape (no `--embedding`/`--rerank` mixing).
#[derive(Debug, Subcommand)]
pub enum UsePurpose {
    /// Pin the embedding stage (`[hybrid.embedding]`).
    Embed(EmbedArgs),
    /// Pin the rerank stage (`[hybrid.reranker]`).
    Rerank(RerankArgs),
}

/// Embedding stage arguments.
#[derive(Debug, Args)]
pub struct EmbedArgs {
    /// Model address `<provider>/<model>`, e.g. `fastembed/bge-small-en-v1.5`
    /// or `openrouter/nvidia/nemotron-3.5-embed-1b:free`.
    pub model: String,
    /// Embedding width. Optional for a provider with a catalog (inferred from
    /// it); required otherwise, because widths are model-specific.
    #[arg(long)]
    pub dims: Option<u32>,
}

/// Rerank stage arguments.
#[derive(Debug, Args)]
pub struct RerankArgs {
    /// Model address `<provider>/<model>`.
    pub model: String,
    /// Rerank candidate window.
    #[arg(long)]
    pub window: Option<u32>,
}

/// The model half of a local-cache address (`fastembed/<name>`), refusing a
/// provider that has no local cache at all (NG3).
///
/// # Errors
/// [`Error::Admission`] for a bad address or a provider without a cache.
#[cfg(feature = "hybrid-local")]
fn local_model_name(raw: &str) -> anyhow::Result<&str> {
    let address = parse_address(raw)?;
    let owner = crate::hybrid::provider::provider(address.provider())?;
    if owner.catalog().is_none() {
        return Err(Error::Admission {
            message: format!(
                "provider \"{}\" has no local model cache; models are downloaded by the provider — nothing to fetch or remove",
                owner.name()
            ),
        }
        .into());
    }
    Ok(address.model())
}

/// Runs `models fetch <address>`: looks up the registry, downloads every pinned
/// file with verification and installs atomically (FR-6). The only network
/// step in the model lifecycle; search/index never call it.
///
/// # Errors
/// Returns [`Error::Admission`] for unknown names, transport failures,
/// hash/size mismatches, cap violations and preflight failures.
#[cfg(feature = "hybrid-local")]
pub fn fetch_cmd(args: &FetchArgs) -> anyhow::Result<()> {
    use crate::hybrid::models;
    let entry = models::entry(local_model_name(&args.name)?)?;
    let policy = crate::config::Config::global()?.provisioning.models;
    let source = models::HttpModelSource::with_policy(policy);
    let (dir, installed) = models::fetch_with_policy(entry, &source, args.force, policy)?;
    println!(
        "fetched {} (revision {}) -> {}",
        entry.name,
        entry.revision,
        dir.display()
    );
    // A running daemon caches loaded instances per stage; whenever a
    // revision was actually placed on disk (staging → promote), it keeps
    // serving the old instance until restarted (round-3 muse-3 / round-4
    // C5). A verified-complete fast path changes nothing on disk, so no
    // note. `--force` always installs, so `installed` alone is the whole
    // condition (round-5 muse).
    if installed {
        println!("note: restart a running detached daemon to pick up the new revision");
    }
    Ok(())
}

/// Runs `models list`: prints the registry with cache state, sizes, the
/// provider states and the currently selected pins (FR-7).
///
/// # Errors
/// Returns an internal error when verifying a cached revision fails.
#[cfg(feature = "hybrid-local")]
pub fn list_cmd() -> anyhow::Result<()> {
    use crate::hybrid::models;

    // Provider states (FR-11) and the selected pins (FR-9) come from the
    // merged config (global + project).
    let global = crate::config::Config::global()?;
    let (embed_pin, rerank_pin) = selected_pins();
    let providers_line: Vec<String> = providers()
        .iter()
        .map(|provider| {
            let status = crate::hybrid::config::provider_status(&global.providers, provider.name());
            format!("{}={}", provider.name(), state_label(status.state))
        })
        .collect();
    println!("providers:\t{}", providers_line.join("\t"));
    println!(
        "selected:\tembed={}\trerank={}",
        embed_pin.as_deref().unwrap_or("-"),
        rerank_pin.as_deref().unwrap_or("-")
    );
    // Rows come from the provider catalogs (FR-9): a new provider's models
    // appear here without touching this loop. Size/cache state is local-cache
    // knowledge, so it is looked up in the registry by name.
    for provider in providers() {
        let Some(catalog) = provider.catalog() else {
            continue;
        };
        for row in catalog {
            let entry = models::REGISTRY.iter().find(|entry| entry.name == row.name);
            let (total, cached_bytes, state) = match entry {
                // Shallow per-file size check (no full hashing per invocation;
                // round-3 deepseek-7).
                Some(entry) if models::cached_shallow(entry)? => (
                    human_bytes(entry.total_size()),
                    human_bytes(dir_size(&models::cache_dir(entry.name, entry.revision))),
                    "fetched",
                ),
                Some(entry) => (human_bytes(entry.total_size()), human_bytes(0), "missing"),
                // A catalog row the local registry does not know: no cache to
                // report, but the address is still printable.
                None => (human_bytes(0), human_bytes(0), "not cached locally"),
            };
            println!(
                "{}/{}\t{}\t{total}\t{state}\t{cached_bytes} on disk",
                provider.name(),
                row.name,
                task_label(row.task)
            );
        }
    }
    Ok(())
}

/// Runs `models remove <name>`: removes every cached revision of the model
/// (FR-7). Refuses while a loaded instance holds the shared cache lock,
/// unless `--force` is given (then it deletes anyway with a warning; a
/// running process keeps its open handles — on Windows the OS may still
/// refuse to delete a mapped file, which surfaces here).
///
/// # Errors
/// Admission for unknown names, missing caches, or a live shared lock.
#[cfg(feature = "hybrid-local")]
pub fn remove_cmd(args: &RemoveArgs) -> anyhow::Result<()> {
    use crate::hybrid::models;

    let entry = models::entry(local_model_name(&args.name)?)?;
    // Every cached revision is removed (FR-7), including stale revisions
    // from an older registry pin and partial installs: gate on the model's
    // directory, not on the currently pinned revision directory.
    let pinned_dir = models::cache_dir(entry.name, entry.revision);
    let model_root = match pinned_dir.parent() {
        Some(parent) => parent.to_path_buf(),
        None => {
            return Err(Error::internal("cache path has no parent").into());
        }
    };
    // Sibling staging/backup containers for this model (round-5 F2):
    // killed fetches / force refetches leave orphans next to the root; a
    // remove is the only other reclaim surface. If the root is gone but
    // orphans remain, still clean them (round-5 deepseek F5).
    let parent = match model_root.parent() {
        Some(parent) => parent.to_path_buf(),
        None => return Err(Error::internal("cache path has no parent").into()),
    };
    let staging_container = parent.join(".staging").join(entry.name);
    let backup_container = parent.join(".old").join(entry.name);
    let root_exists = model_root.exists();
    let orphan_exists = staging_container.exists() || backup_container.exists();
    if !root_exists && !orphan_exists {
        return Err(Error::Admission {
            message: format!(
                "model \"{}\" is not fetched (nothing to remove); run `docsbase models fetch fastembed/{}`",
                entry.name, entry.name
            ),
        }
        .into());
    }

    // Exclusive, non-blocking probe of the model-root `.lock` (the lock
    // lives at the root, shared by loaded instances for their lifetime and
    // held exclusively by an in-flight fetch — including its staging
    // phase, round-2 D2/D3). Contention → Admission unless `--force`.
    //
    // The root is created (if absent) BEFORE locking even on the
    // orphan-only path: an existence snapshot is not a lock, so a fetch
    // starting between the snapshot and the sweep could otherwise have its
    // live staging deleted (round-5 F5). Creating the root here makes both
    // sides contend on the same inode, exactly like a fetch does.
    if !model_root.exists() {
        std::fs::create_dir_all(&model_root).map_err(|err| {
            Error::internal_with_source(format!("create {}", model_root.display()), err)
        })?;
    }
    let lock_path = model_root.join(".lock");
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|err| Error::internal_with_source(format!("open {}", lock_path.display()), err))?;
    // Leaked `'static` lock, same pattern as `take_shared_lock`;
    // removal happens once per process invocation, so the leak is
    // bounded and deliberate (matches the shared-lock design).
    let lock: &'static mut fd_lock::RwLock<std::fs::File> =
        Box::leak(Box::new(fd_lock::RwLock::new(file)));
    let guard = match lock.try_write() {
        Ok(guard) => Some(guard),
        Err(_) if args.force => {
            eprintln!(
                "warning: {} is loaded/in use (shared lock held); --force deletes anyway",
                entry.name
            );
            None
        }
        Err(_) => {
            // Never delete the root here: `root_exists` is only a snapshot,
            // so the lock winner may have created/opened this very root, and
            // unlinking it would unlink its live lock (round-5 F5).
            return Err(Error::Admission {
                message: format!(
                    "model \"{}\" is loaded/in use; stop the daemon (or pass --force) then retry",
                    entry.name
                ),
            }
            .into());
        }
    };

    // Keep the guard alive while deleting (Linux/macOS tolerate it; on
    // Windows the OS may refuse to delete an open/mapped file — surface it).
    // Containers are swept BEFORE the root is deleted: the lock inode
    // lives inside the root, so deleting the root first would unlink it
    // and let a concurrent fetch win a fresh lock before the sweep
    // (round-5 deepseek F1).
    let _ = std::fs::remove_dir_all(&staging_container);
    let _ = std::fs::remove_dir_all(&backup_container);
    std::fs::remove_dir_all(&model_root).map_err(|err| {
        Error::internal_with_source(format!("remove {}", model_root.display()), err)
    })?;
    drop(guard);
    println!("removed {} (all cached revisions)", entry.name);
    Ok(())
}

/// Depth-first byte count of a directory (cache sizes for `models list`).
#[cfg(feature = "hybrid-local")]
fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    if let Ok(read) = std::fs::read_dir(dir) {
        for entry in read.flatten() {
            let path = entry.path();
            if path.is_dir() {
                total += dir_size(&path);
            } else if let Ok(metadata) = std::fs::metadata(&path) {
                total += metadata.len();
            }
        }
    }
    total
}

/// Provider state label for `models list`.
#[cfg(feature = "hybrid-local")]
fn state_label(state: crate::hybrid::config::ProviderState) -> &'static str {
    use crate::hybrid::config::ProviderState;
    match state {
        ProviderState::Unknown => "unknown",
        ProviderState::NotConnected => "not-connected",
        ProviderState::Connected => "connected",
        ProviderState::Broken => "broken",
    }
}

/// Selected hybrid pins from the merged config (global + project), FR-9.
///
/// Rendered as `<provider>/<model>` addresses (rerank keeps its window), so a
/// user can copy the line straight back into `models use`.
#[cfg(feature = "hybrid-local")]
fn selected_pins() -> (Option<String>, Option<String>) {
    let mut embed = None;
    let mut rerank = None;
    let mut collect = |root: &toml::Value| {
        let Some(hybrid) = root.get("hybrid").and_then(toml::Value::as_table) else {
            return;
        };
        if let Some(stage) = hybrid.get("embedding").and_then(toml::Value::as_table)
            && let (Some(provider), Some(model)) = (
                stage.get("provider").and_then(toml::Value::as_str),
                stage.get("model").and_then(toml::Value::as_str),
            )
        {
            embed = Some(format!("{provider}/{model}"));
        }
        if let Some(stage) = hybrid.get("reranker").and_then(toml::Value::as_table)
            && let (Some(provider), Some(model)) = (
                stage.get("provider").and_then(toml::Value::as_str),
                stage.get("model").and_then(toml::Value::as_str),
            )
        {
            let window = stage
                .get("window")
                .and_then(toml::Value::as_integer)
                .unwrap_or(i64::from(DEFAULT_RERANK_WINDOW));
            let window = u32::try_from(window).unwrap_or(DEFAULT_RERANK_WINDOW);
            rerank = Some(format!("{provider}/{model}@w{window}"));
        }
    };
    if let Ok(path) = global_config_file()
        && let Ok(Some(root)) = read_edit_document(&path)
    {
        collect(&root);
    }
    if let Ok(cwd) = std::env::current_dir()
        && let Ok(Some(root)) = read_edit_document(&cwd.join(".docsbase.toml"))
    {
        collect(&root);
    }
    (embed, rerank)
}

fn task_label(task: Task) -> &'static str {
    match task {
        Task::Embedding => "embedding",
        Task::Rerank => "rerank",
    }
}

#[cfg(feature = "hybrid-local")]
fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024 && unit < UNITS.len() - 1 {
        value /= 1024;
        unit += 1;
    }
    format!("{value} {}", UNITS[unit])
}

/// Runs the `models use` command (FR-8).
///
/// # Errors
/// Returns [`Error::Admission`] for invalid arguments, a missing feature
/// build, probe failures, or filesystem errors.
pub fn run(args: &UseArgs) -> anyhow::Result<()> {
    let scope = resolve_scope(args)?;

    let (stage_key, stage, probe) = match &args.purpose {
        UsePurpose::Embed(embed) => {
            let cfg = resolve_embed_stage(embed, !args.dry_run)?;
            let mut stage = toml::map::Map::new();
            stage.insert(
                "provider".to_owned(),
                toml::Value::String(cfg.provider.clone()),
            );
            stage.insert("model".to_owned(), toml::Value::String(cfg.model.clone()));
            stage.insert(
                "dimensions".to_owned(),
                toml::Value::Integer(i64::from(cfg.dimensions)),
            );
            stage.insert("normalize".to_owned(), toml::Value::Boolean(cfg.normalize));
            ("embedding", stage, StageProbe::Embedding(cfg))
        }
        UsePurpose::Rerank(rerank) => {
            let cfg = resolve_rerank_stage(rerank, !args.dry_run)?;
            let mut stage = toml::map::Map::new();
            stage.insert(
                "provider".to_owned(),
                toml::Value::String(cfg.provider.clone()),
            );
            stage.insert("model".to_owned(), toml::Value::String(cfg.model.clone()));
            stage.insert(
                "window".to_owned(),
                toml::Value::Integer(i64::from(cfg.window)),
            );
            ("reranker", stage, StageProbe::Reranker(cfg))
        }
    };

    // The pre-lock snapshot is only for advisory output (notes, dry-run
    // preview). The real read-merge-write re-runs under the inter-process
    // lock, so two concurrent `models use` writers cannot lost-update each
    // other's stages (panel round-2 P1).
    let path = match &scope {
        Scope::Project(root) => root.join(".docsbase.toml"),
        Scope::Global => global_config_file()?,
    };
    let existing = read_edit_base(&path)?;
    let global = project_global(&path)?;
    let (table, resolved) = merge_stage_for_file(
        &path,
        existing.as_ref(),
        stage_key,
        stage.clone(),
        global.as_ref(),
    )?;
    let summary = resolved.as_ref().unwrap_or(&table);
    if let Some(note) = free_route_note(summary) {
        eprintln!("{note}");
    }
    if stage_key == "embedding" {
        let old_effective = if resolved.is_some() {
            match &existing {
                Some(document) => v2_hybrid_summary(&path, document, global.as_ref()).ok(),
                None => global.as_ref().map(effective_hybrid_summary),
            }
        } else {
            None
        };
        if let Some(note) =
            repin_embedding_note(old_effective.as_ref().or(existing.as_ref()), summary)
        {
            eprintln!("{note}");
        }
    }
    if args.dry_run {
        // Preview the full merged file exactly as the write would produce it
        // (unrelated keys preserved; panel C12).
        let preview = preview_merged(existing.as_ref(), &table);
        print!("{}", render_edit_document(&preview)?);
        return Ok(());
    }
    if resolved.is_none() {
        // The v2 merge already checked its serialized candidate.
        render_edit_document(&preview_merged(existing.as_ref(), &table))?;
    }

    probe_stage(&probe)?;

    // Read-merge-write under `with_config_write_lock` (C13): `stage` is
    // re-merged against the file state observed under the lock, so two
    // concurrent `models use` writers cannot lost-update each other.
    let finalized = apply_stage_locked(&path, stage_key, stage)?;
    print_summary(&finalized);
    Ok(())
}

/// Applies one stage to a config file under the inter-process write lock:
/// re-reads the current file inside the lock, merges, writes, returns the
/// merged table (panel round-2 P1: read-merge-write must be atomic).
fn apply_stage_locked(
    path: &std::path::Path,
    stage_key: &str,
    stage: toml::map::Map<String, toml::Value>,
) -> anyhow::Result<toml::Value> {
    apply_stage_locked_with_wait(path, stage_key, stage, std::thread::sleep)
}

/// Uses the real write-lock path with a per-call retry observer for tests.
fn apply_stage_locked_with_wait(
    path: &std::path::Path,
    stage_key: &str,
    stage: toml::map::Map<String, toml::Value>,
    wait: impl FnMut(std::time::Duration),
) -> anyhow::Result<toml::Value> {
    crate::config::paths::with_config_write_lock_with_wait(
        path,
        || {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|err| {
                    Error::internal_with_source(format!("create {}", parent.display()), err)
                })?;
            }
            let current = read_edit_base(path)?;
            let global = project_global(path)?;
            let (table, resolved) =
                merge_stage_for_file(path, current.as_ref(), stage_key, stage, global.as_ref())?;
            write_project_toml(path, current.as_ref(), &table)?;
            Ok(resolved.unwrap_or(table))
        },
        wait,
    )
}

/// Reads a bounded source and seeds v2 when creating a global file.
fn read_edit_base(path: &std::path::Path) -> anyhow::Result<Option<toml::Value>> {
    let document = read_edit_document(path)?;
    let global = path.file_name().is_some_and(|name| name == "config.toml");
    Ok(document.or_else(|| global.then(crate::config::source::new_global_document)))
}

/// Where `models use` writes: the project `.docsbase.toml` or the machine
/// config (FR-8).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Scope {
    /// Project root holding `.docsbase.toml`.
    Project(PathBuf),
    /// Machine-wide `config.toml`.
    Global,
}

/// Resolves the write scope (FR-8): `--global` targets the machine config
/// and is required outside a project; both `--local`/`--global` error;
/// `--path` overrides the project root and cannot combine with `--global`.
///
/// # Errors
/// Admission for flag conflicts or outside-project use without `--global`.
fn resolve_scope(args: &UseArgs) -> anyhow::Result<Scope> {
    if args.local && args.global {
        return Err(Error::Admission {
            message: "--local and --global are mutually exclusive".to_owned(),
        }
        .into());
    }
    if args.path.is_some() && args.global {
        return Err(Error::Admission {
            message: "--path cannot be combined with --global (the global config lives in DOCSBASE_CONFIG_DIR)"
                .to_owned(),
        }
        .into());
    }
    if args.global {
        return Ok(Scope::Global);
    }
    let root = match &args.path {
        Some(path) => path.clone(),
        None => std::env::current_dir()
            .map_err(|err| Error::internal_with_source("resolve current directory", err))?,
    };
    if !root.join(".docsbase.toml").exists() {
        return Err(Error::Admission {
            message: format!(
                "not inside a project: {} has no .docsbase.toml; pass --global to write the machine config",
                root.display()
            ),
        }
        .into());
    }
    Ok(Scope::Project(root))
}

/// The hybrid stage a purpose selects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Segment {
    Embedding,
    Rerank,
}

impl Segment {
    fn label(self) -> &'static str {
        match self {
            Segment::Embedding => "embedding",
            Segment::Rerank => "rerank",
        }
    }
}

/// Splits an address and adds the catalog hint the syntax-only parser cannot
/// give: a bare name that a provider's catalog knows gets its corrected
/// address (FR-2).
fn parse_address(raw: &str) -> anyhow::Result<ModelAddress<'_>> {
    match ModelAddress::parse(raw) {
        Ok(address) => Ok(address),
        Err(err) => {
            let bare = raw.trim();
            let suggestion = providers().iter().find_map(|provider| {
                provider
                    .catalog()?
                    .iter()
                    .find(|model| model.name == bare)
                    .map(|_| format!("{}/{bare}", provider.name()))
            });
            match suggestion {
                Some(address) => Err(Error::Admission {
                    message: format!(
                        "\"{bare}\" is not a model address; use \"{address}\" (providers: {})",
                        crate::hybrid::provider::provider_names()
                    ),
                }
                .into()),
                None => Err(err.into()),
            }
        }
    }
}

/// A provider that must be usable in this build and must have a catalog entry
/// for `model`, when it has a catalog at all.
///
/// # Errors
/// [`Error::Admission`] for a feature-off build, a model missing from a closed
/// catalog, or a catalog row that serves the other stage.
fn catalog_row(
    provider: &'static dyn Provider,
    segment: Segment,
    model: &str,
) -> anyhow::Result<Option<CatalogModel>> {
    let Some(catalog) = provider.catalog() else {
        return Ok(None);
    };
    let Some(row) = catalog.iter().find(|row| row.name == model) else {
        return Err(Error::Admission {
            message: format!(
                "\"{model}\" is not in the {} catalog; run `docsbase models list`",
                provider.name()
            ),
        }
        .into());
    };
    let wanted = match segment {
        Segment::Embedding => Task::Embedding,
        Segment::Rerank => Task::Rerank,
    };
    if row.task != wanted {
        return Err(Error::Admission {
            message: format!(
                "\"{model}\" is a {} model, not for {}; pick from `docsbase models list`",
                task_label(row.task),
                segment.label()
            ),
        }
        .into());
    }
    Ok(Some(*row))
}

/// Resolves the embedding stage into `(provider, dimensions)`.
///
/// # Errors
/// Admission for a bad address, a feature-off provider, an unknown model, a
/// wrong-task row, and dims that are missing (no catalog) or mismatched.
fn resolve_embed_stage(
    args: &EmbedArgs,
    check_capability: bool,
) -> anyhow::Result<crate::hybrid::EmbeddingCfg> {
    let address = parse_address(&args.model)?;
    let provider = crate::hybrid::provider::provider(address.provider())?;
    // A provider this build cannot use says so, instead of pretending it has no
    // catalog (the message `main` produced for fastembed without the feature).
    // `--dry-run` previews a file without probing, so it skips the capability
    // check as it always has.
    if check_capability && !provider.enabled() {
        return Err(provider.feature_missing().into());
    }
    let row = catalog_row(provider, Segment::Embedding, address.model())?;
    let dims = match (row.and_then(|row| row.dims), args.dims) {
        // A catalog row is authoritative (FR-9): `--dims` may only agree.
        (Some(registry_dims), Some(given)) => {
            let registry_dims = u32::try_from(registry_dims)
                .map_err(|_| Error::internal("registry dimensions out of range"))?;
            if given != registry_dims {
                return Err(Error::Admission {
                    message: format!(
                        "--dims {given} does not match the registry ({registry_dims}); the registry row is authoritative"
                    ),
                }
                .into());
            }
            registry_dims
        }
        (Some(registry_dims), None) => u32::try_from(registry_dims)
            .map_err(|_| Error::internal("registry dimensions out of range"))?,
        (None, Some(0)) => {
            return Err(Error::Admission {
                message: "--dims must be positive".to_owned(),
            }
            .into());
        }
        (None, Some(given)) => given,
        (None, None) => {
            return Err(Error::Admission {
                message: format!(
                    "--dims is required for {} (no catalog; widths are model-specific)",
                    provider.name()
                ),
            }
            .into());
        }
    };
    // The provider gets the final say on its own stage shape.
    Ok(provider.resolve_embedding(Some(address.model()), Some(dims), true)?)
}

/// Resolves the rerank stage into `(provider, window)`.
///
/// # Errors
/// Admission for a bad address, a feature-off provider, an unknown model, a
/// wrong-task row and out-of-range windows.
fn resolve_rerank_stage(
    args: &RerankArgs,
    check_capability: bool,
) -> anyhow::Result<crate::hybrid::RerankerCfg> {
    let address = parse_address(&args.model)?;
    let provider = crate::hybrid::provider::provider(address.provider())?;
    if check_capability && !provider.enabled() {
        return Err(provider.feature_missing().into());
    }
    catalog_row(provider, Segment::Rerank, address.model())?;
    let window = resolve_window(args.window)?;
    Ok(provider.resolve_reranker(Some(address.model()), window)?)
}

/// Rerank window with bounds checking; default when omitted.
///
/// # Errors
/// Admission for out-of-range windows.
fn resolve_window(window: Option<u32>) -> anyhow::Result<u32> {
    match window {
        None => Ok(DEFAULT_RERANK_WINDOW),
        Some(value) if (MIN_RERANK_WINDOW..=MAX_RERANK_WINDOW).contains(&value) => Ok(value),
        Some(value) => Err(Error::Admission {
            message: format!(
                "--window must be {MIN_RERANK_WINDOW}..={MAX_RERANK_WINDOW} (got {value})"
            ),
        }
        .into()),
    }
}

fn v2_document(root: Option<&toml::Value>) -> bool {
    root.and_then(|root| root.get("config_version"))
        .and_then(toml::Value::as_integer)
        == Some(2)
}

fn project_global(path: &Path) -> crate::error::Result<Option<crate::config::Config>> {
    path.file_name()
        .is_some_and(|name| name == ".docsbase.toml")
        .then(crate::config::Config::global)
        .transpose()
}

fn merge_stage_for_file(
    path: &Path,
    existing: Option<&toml::Value>,
    stage_key: &str,
    stage: toml::Table,
    global: Option<&crate::config::Config>,
) -> anyhow::Result<(toml::Value, Option<toml::Value>)> {
    let merged = merge_stage(existing, stage_key, stage)?;
    let v2 = v2_document(existing) || global.is_some_and(|config| config.vector_store.is_some());
    let effective = v2
        .then(|| v2_hybrid_summary(path, &preview_merged(existing, &merged), global))
        .transpose()?;
    Ok((merged, effective))
}

fn v2_hybrid_summary(
    path: &Path,
    document: &toml::Value,
    global: Option<&crate::config::Config>,
) -> anyhow::Result<toml::Value> {
    // Both callers use config.toml for global scope and .docsbase.toml
    // for project scope. Validation runs again inside the write lock.
    use crate::config::{schema::SourceId, source::SourceLayer};
    let source = if path
        .file_name()
        .is_some_and(|name| name == ".docsbase.toml")
    {
        SourceId::Project(path.to_owned())
    } else {
        SourceId::Global(path.to_owned())
    };
    let rendered = render_edit_document(document)?;
    let layer = SourceLayer::parse(source, &rendered)?;
    Ok(effective_hybrid_summary(
        &crate::config::resolve::resolve_v2_edit(&layer, global)?,
    ))
}

fn effective_hybrid_summary(config: &crate::config::Config) -> toml::Value {
    toml::Value::Table(toml::Table::from_iter([(
        "hybrid".to_owned(),
        toml::Value::Table(crate::config::migrate::hybrid_table(&config.hybrid_cfg)),
    )]))
}

/// Merges the selected stage into the existing `hybrid` table, preserving
/// every other stage and key (FR-8). Validates the merged result, so a
/// stale bad value in the untouched stage fails here with a fix hint.
fn merge_stage(
    existing: Option<&toml::Value>,
    stage_key: &str,
    stage: toml::map::Map<String, toml::Value>,
) -> anyhow::Result<toml::Value> {
    let mut hybrid = match existing.and_then(|root| root.get("hybrid")).cloned() {
        Some(toml::Value::Table(table)) => table,
        Some(toml::Value::Boolean(enabled)) if v2_document(existing) => {
            let config = if enabled {
                crate::hybrid::HybridCfg::enabled_with_defaults()
            } else {
                crate::hybrid::HybridCfg::default()
            };
            crate::config::migrate::hybrid_table(&config)
        }
        // Bool shorthand or absent: start from an enabled empty table;
        // ranking falls back to the file default downstream.
        _ => toml::map::Map::new(),
    };
    hybrid.insert("enabled".to_owned(), toml::Value::Boolean(true));
    hybrid.insert(stage_key.to_owned(), toml::Value::Table(stage));
    if !v2_document(existing) {
        validate_hybrid_table(&hybrid)?;
    }
    let mut root = toml::map::Map::new();
    root.insert("hybrid".to_owned(), toml::Value::Table(hybrid));
    Ok(toml::Value::Table(root))
}

/// The merged file root the write path would persist: the existing root
/// with its `hybrid` table replaced by the resolved one. When no file
/// exists yet, the resolved table is the whole preview.
fn preview_merged(existing: Option<&toml::Value>, table: &toml::Value) -> toml::Value {
    match existing {
        Some(root) => {
            let mut merged = root.clone();
            if let Some(map) = merged.as_table_mut() {
                let hybrid = table
                    .get("hybrid")
                    .cloned()
                    .unwrap_or_else(|| toml::Value::Table(toml::map::Map::new()));
                map.insert("hybrid".to_owned(), hybrid);
            }
            merged
        }
        None => table.clone(),
    }
}

/// Validates the merged `hybrid` table: flag arguments were checked on the
/// way in, but preserved stages pass through untouched — a stale window,
/// zero dims, blank model id, unknown provider or fastembed normalize=false
/// must fail here with a fix hint, not later at index time.
fn validate_hybrid_table(hybrid: &toml::map::Map<String, toml::Value>) -> anyhow::Result<()> {
    validate_embedding_stage(hybrid)?;
    validate_reranker_stage(hybrid)?;
    if let Some(ranking) = hybrid.get("ranking").and_then(toml::Value::as_str)
        && ranking != "lexical"
        && ranking != "rrf"
    {
        return Err(Error::Admission {
                message: format!(
                    "existing hybrid.ranking {ranking:?} is unknown (want \"lexical\" or \"rrf\"); edit .docsbase.toml"
                ),
            }
            .into());
    }
    Ok(())
}

/// Validates the preserved (or newly merged) embedding stage: provider
/// allowlist and the fastembed `normalize=true` contract (round-3
/// deepseek-5).
fn validate_embedding_stage(hybrid: &toml::map::Map<String, toml::Value>) -> anyhow::Result<()> {
    if let Some(stage) = hybrid.get("embedding").and_then(toml::Value::as_table) {
        let model = stage
            .get("model")
            .and_then(toml::Value::as_str)
            .unwrap_or_default();
        if model.trim().is_empty() {
            return Err(Error::Admission {
                message: "existing hybrid.embedding.model is blank (run `docsbase models use embed <model>` to fix)"
                    .to_owned(),
            }
            .into());
        }
        let dims = stage
            .get("dimensions")
            .and_then(toml::Value::as_integer)
            .unwrap_or(0);
        if dims <= 0 {
            return Err(Error::Admission {
                message: "existing hybrid.embedding.dimensions must be positive (run `docsbase models use embed <model>` to fix)"
                    .to_owned(),
            }
            .into());
        }
        let provider = stage.get("provider").and_then(toml::Value::as_str);
        let Some(provider_name) = provider else {
            return Err(Error::Admission {
                message: "existing hybrid.embedding.provider is missing (run `docsbase models use embed <model>` to fix)"
                    .to_owned(),
            }
            .into());
        };
        // Registry lookup, then a provider-owned capability check: no names
        // here, so a third provider validates like the built-in ones (FR-10).
        let provider = crate::hybrid::provider::provider(provider_name).map_err(|_| {
            Error::Admission {
                message: format!(
                    "existing hybrid.embedding.provider {provider_name:?} is unknown (registered: {}; run `docsbase models use embed <model>` to fix)",
                    crate::hybrid::provider::provider_names()
                ),
            }
        })?;
        if provider.requires_normalize()
            && !stage
                .get("normalize")
                .and_then(toml::Value::as_bool)
                .unwrap_or(true)
        {
            return Err(Error::Admission {
                message: format!(
                    "existing hybrid.embedding.normalize must be true for {} (run `docsbase models use embed <model>` to fix)",
                    provider.name()
                ),
            }
            .into());
        }
    }
    Ok(())
}

/// Validates the preserved (or newly merged) reranker stage: provider
/// allowlist (round-3 deepseek-5).
fn validate_reranker_stage(hybrid: &toml::map::Map<String, toml::Value>) -> anyhow::Result<()> {
    if let Some(stage) = hybrid.get("reranker").and_then(toml::Value::as_table) {
        let model = stage
            .get("model")
            .and_then(toml::Value::as_str)
            .unwrap_or_default();
        if model.trim().is_empty() {
            return Err(Error::Admission {
                message: "existing hybrid.reranker.model is blank (run `docsbase models use rerank <model>` to fix)"
                    .to_owned(),
            }
            .into());
        }
        let provider = stage.get("provider").and_then(toml::Value::as_str);
        let Some(provider_name) = provider else {
            return Err(Error::Admission {
                message: "existing hybrid.reranker.provider is missing (run `docsbase models use rerank <model>` to fix)"
                    .to_owned(),
            }
            .into());
        };
        crate::hybrid::provider::provider(provider_name).map_err(|_| Error::Admission {
            message: format!(
                "existing hybrid.reranker.provider {provider_name:?} is unknown (registered: {}; run `docsbase models use rerank <model>` to fix)",
                crate::hybrid::provider::provider_names()
            ),
        })?;
        if let Some(window) = stage.get("window").and_then(toml::Value::as_integer) {
            let valid = u32::try_from(window)
                .is_ok_and(|value| (MIN_RERANK_WINDOW..=MAX_RERANK_WINDOW).contains(&value));
            if !valid {
                return Err(Error::Admission {
                    message: format!(
                        "existing hybrid.reranker.window {window} out of range {MIN_RERANK_WINDOW}..={MAX_RERANK_WINDOW} (pass --window to fix)"
                    ),
                }
                .into());
            }
        }
    }
    Ok(())
}

/// Re-pin note (FR-13): when the embedding pin changes, existing vectors are
/// keyed by the old id and must be re-embedded; the ANN tier is invalidated
/// for the project. Pure: returns the note text (printed on the write path
/// and dry-run before any probe); `None` when nothing changed.
fn repin_embedding_note(existing: Option<&toml::Value>, table: &toml::Value) -> Option<String> {
    let old = existing.and_then(|root| {
        root.get("hybrid")
            .and_then(toml::Value::as_table)
            .and_then(|hybrid| hybrid.get("embedding"))
            .and_then(toml::Value::as_table)
    });
    let new = table
        .get("hybrid")
        .and_then(toml::Value::as_table)
        .and_then(|hybrid| hybrid.get("embedding"))
        .and_then(toml::Value::as_table);
    let pin_of = |stage: &toml::map::Map<String, toml::Value>| -> Option<String> {
        let provider = stage.get("provider").and_then(toml::Value::as_str)?;
        let model = stage.get("model").and_then(toml::Value::as_str)?;
        let dims = stage.get("dimensions").and_then(toml::Value::as_integer)?;
        let normalize = stage
            .get("normalize")
            .and_then(toml::Value::as_bool)
            .unwrap_or(true);
        let cfg = crate::hybrid::EmbeddingCfg {
            provider: provider.to_owned(),
            model: model.to_owned(),
            dimensions: u32::try_from(dims).ok()?,
            normalize,
        };
        Some(crate::hybrid::config::embedding_model_id(&cfg))
    };
    match (old.and_then(pin_of), new.and_then(pin_of)) {
        (Some(old_pin), Some(new_pin)) if old_pin != new_pin => Some(format!(
            "note: embedding pin changed from {old_pin} to {new_pin}; existing vectors will be re-embedded and the ANN tier invalidated"
        )),
        (None, Some(_)) => {
            Some("note: first embedding pin; backfill will index vectors".to_owned())
        }
        _ => None,
    }
}

/// One-line privacy note for free-tier routes (FR-33): hybrid itself is an
/// explicit opt-in, but the free-vs-paid distinction is stated once, on both
/// dry-run and write paths. Pure for unit tests.
fn free_route_note(table: &toml::Value) -> Option<String> {
    let hybrid = table.get("hybrid")?.as_table()?;
    let mut routes = Vec::new();
    for stage in ["embedding", "reranker"] {
        let model = hybrid
            .get(stage)
            .and_then(|value| value.get("model"))
            .and_then(toml::Value::as_str)
            .unwrap_or_default();
        if model.contains(":free") {
            routes.push(format!("{stage} ({model})"));
        }
    }
    if routes.is_empty() {
        return None;
    }
    Some(format!(
        "note: free route(s) {} may train on prompts and rotate monthly; paid pins stay available via models use",
        routes.join(", ")
    ))
}
/// A resolved stage awaiting its pre-write probe (FR-8).
enum StageProbe {
    Embedding(crate::hybrid::EmbeddingCfg),
    Reranker(crate::hybrid::RerankerCfg),
}

/// Probes the resolved stage before writing (FR-8). The provider owns the
/// probe — fastembed validates the runtime and the cached model offline,
/// `OpenRouter` performs exactly one embed and one rerank — so this stays a
/// registry lookup with no provider names (ADR-18, NFR-2).
///
/// # Errors
/// Admission for missing provider/runtime/model or a rejected probe;
/// `Internal` for an incompatible response schema.
fn probe_stage(probe: &StageProbe) -> anyhow::Result<()> {
    match probe {
        StageProbe::Embedding(cfg) => {
            let provider = crate::hybrid::provider::provider(&cfg.provider)?;
            Ok(provider.probe_embedding(cfg)?)
        }
        StageProbe::Reranker(cfg) => {
            let provider = crate::hybrid::provider::provider(&cfg.provider)?;
            Ok(provider.probe_reranker(cfg)?)
        }
    }
}

/// Global config file (`DOCSBASE_CONFIG_DIR` override honored).
///
/// # Errors
/// Returns [`Error::Internal`] when the config directory cannot be determined.
fn global_config_file() -> anyhow::Result<PathBuf> {
    Ok(crate::config::paths::config_dir()?.join("config.toml"))
}

/// Writes the merged table into the global config, preserving every other
/// section including `[providers]` (FR-1: providers live only in global).
/// Creates the config directory on first use.
#[cfg(test)]
fn write_global_toml(existing: Option<&toml::Value>, table: &toml::Value) -> anyhow::Result<()> {
    let path = global_config_file()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            Error::internal_with_source(format!("create {}", parent.display()), err)
        })?;
    }
    // Cross-process serialization with `connect`'s provider writes (C13).
    crate::config::paths::with_config_write_lock(&path, || {
        write_project_toml(&path, existing, table)
    })
}

/// Merges the resolved `hybrid` table into a config file, preserving
/// every other key. Comments are not preserved by the TOML round-trip.
/// The write is atomic: readers see the old or the new file, never a
/// half-written one (same temp + rename pattern as the daemon state).
fn write_project_toml(
    path: &std::path::Path,
    existing: Option<&toml::Value>,
    table: &toml::Value,
) -> anyhow::Result<()> {
    let hybrid = table
        .get("hybrid")
        .ok_or_else(|| Error::internal("resolved config has no hybrid table; refusing to write"))?;
    let mut root = existing
        .cloned()
        .unwrap_or_else(|| toml::Value::Table(toml::map::Map::new()));
    let map = root.as_table_mut().ok_or_else(|| {
        Error::internal(format!(
            "existing {} is not a TOML table; refusing to overwrite",
            path.display()
        ))
    })?;
    map.insert("hybrid".to_owned(), hybrid.clone());
    let rendered = render_edit_document(&root)?;
    let tmp = path.with_extension("toml.tmp");
    // Temp + fsync + rename, like every other atomic publish in the feature
    // (round-5 deepseek: a plain `write` can leave a truncated config after
    // a power loss even though the rename itself is atomic).
    let file = std::fs::File::create(&tmp)
        .map_err(|err| Error::internal_with_source(format!("create {}", tmp.display()), err))?;
    let mut writer = std::io::BufWriter::new(&file);
    std::io::Write::write_all(&mut writer, rendered.as_bytes())
        .map_err(|err| Error::internal_with_source(format!("write {}", tmp.display()), err))?;
    std::io::Write::flush(&mut writer)
        .map_err(|err| Error::internal_with_source(format!("flush {}", tmp.display()), err))?;
    drop(writer);
    file.sync_all()
        .map_err(|err| Error::internal_with_source(format!("fsync {}", tmp.display()), err))?;
    drop(file);
    std::fs::rename(&tmp, path)
        .map_err(|err| Error::internal_with_source(format!("publish {}", path.display()), err))?;
    Ok(())
}

/// Prints pins, storage estimate and the reload note.
fn print_summary(table: &toml::Value) {
    use crate::hybrid::EmbeddingCfg;
    use crate::hybrid::config::embedding_model_id;

    if let Some(stage) = table
        .get("hybrid")
        .and_then(|hybrid| hybrid.get("embedding"))
        .and_then(toml::Value::as_table)
    {
        let dims = stage
            .get("dimensions")
            .and_then(toml::Value::as_integer)
            .unwrap_or_default();
        let model = stage
            .get("model")
            .and_then(toml::Value::as_str)
            .unwrap_or_default();
        let provider = stage
            .get("provider")
            .and_then(toml::Value::as_str)
            .unwrap_or(PROVIDER_OPENROUTER);
        // `normalize` is part of the cache key (`@l2` vs `@raw`), so the
        // summary must read the stage's value, not assume the default.
        let normalize = stage
            .get("normalize")
            .and_then(toml::Value::as_bool)
            .unwrap_or(true);
        let pin = if cfg!(feature = "hybrid-local") {
            embedding_model_id(&EmbeddingCfg {
                provider: provider.to_owned(),
                model: model.to_owned(),
                dimensions: u32::try_from(dims).unwrap_or_default(),
                normalize,
            })
        } else {
            format!("{provider}/{model}")
        };
        println!("embedding pin: {pin} (~{} bytes/chunk)", dims * 4);
    }
    if let Some(stage) = table
        .get("hybrid")
        .and_then(|hybrid| hybrid.get("reranker"))
        .and_then(toml::Value::as_table)
    {
        let model = stage
            .get("model")
            .and_then(toml::Value::as_str)
            .unwrap_or_default();
        let provider = stage
            .get("provider")
            .and_then(toml::Value::as_str)
            .unwrap_or(PROVIDER_OPENROUTER);
        println!("rerank pin: {provider}/{model}");
    }
    println!("comments in .docsbase.toml are not preserved by this rewrite;");
    println!("applies on the next project open (restart a running detached daemon).");
}
#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    #[cfg(feature = "hybrid-remote")]
    use std::sync::Mutex;

    use super::*;
    #[cfg(feature = "hybrid-remote")]
    use crate::hybrid::wire::{Transport, TransportResponse};

    use crate::cli::test_env::env_guard;

    #[allow(unsafe_code)] // env mutation is confined to this locked section
    fn with_env<K: AsRef<OsStr>, V: AsRef<OsStr>>(key: K, value: V, f: impl FnOnce()) {
        with_envs(&[(key, value)], f);
    }

    /// Like [`with_env`] but sets several variables atomically under the
    /// shared env lock (nested `with_env` calls would deadlock).
    #[allow(unsafe_code)] // env mutation is confined to this locked section
    fn with_envs<K: AsRef<OsStr>, V: AsRef<OsStr>>(pairs: &[(K, V)], f: impl FnOnce()) {
        let _guard = env_guard();
        // std::env::{set_var,remove_var} are unsafe in edition 2024.
        // SAFETY: env vars are only mutated inside this lock, and the test
        // process runs a single thread at this point (no concurrent access).
        let prev: Vec<(std::ffi::OsString, Option<std::ffi::OsString>)> = pairs
            .iter()
            .map(|(key, _)| (key.as_ref().to_os_string(), std::env::var_os(key.as_ref())))
            .collect();
        unsafe {
            for (key, value) in pairs {
                std::env::set_var(key.as_ref(), value);
            }
        }
        f();
        // SAFETY: same single-threaded critical section as above.
        unsafe {
            for (key, old) in prev {
                match old {
                    Some(value) => std::env::set_var(&key, value),
                    None => std::env::remove_var(&key),
                }
            }
        }
    }

    /// Like [`with_env`] but guarantees the variable is absent for `f`
    /// (the missing-key probe must test the truly-unset case).
    #[cfg_attr(not(feature = "hybrid-remote"), allow(dead_code))]
    #[allow(unsafe_code)]
    fn without_env<K: AsRef<OsStr>>(key: K, f: impl FnOnce()) {
        let _guard = env_guard();
        let prev = std::env::var_os(key.as_ref());
        unsafe {
            std::env::remove_var(key.as_ref());
        }
        f();
        // SAFETY: same single-threaded critical section as above.
        unsafe {
            if let Some(v) = prev {
                std::env::set_var(key.as_ref(), v);
            }
        }
    }

    fn parse(toml_text: &str) -> toml::Value {
        toml::from_str(toml_text).expect("test TOML parses")
    }

    fn embed_args(model: &str, dims: Option<u32>) -> EmbedArgs {
        EmbedArgs {
            model: model.to_owned(),
            dims,
        }
    }

    #[cfg_attr(not(feature = "hybrid-local"), allow(dead_code))]
    fn rerank_args(model: &str, window: Option<u32>) -> RerankArgs {
        RerankArgs {
            model: model.to_owned(),
            window,
        }
    }

    fn use_args(purpose: UsePurpose) -> UseArgs {
        UseArgs {
            purpose,
            dry_run: true,
            path: None,
            global: false,
            local: false,
        }
    }

    fn embedding_stage(
        provider: &str,
        model: &str,
        dims: u32,
    ) -> toml::map::Map<String, toml::Value> {
        let mut stage = toml::map::Map::new();
        stage.insert(
            "provider".to_owned(),
            toml::Value::String(provider.to_owned()),
        );
        stage.insert("model".to_owned(), toml::Value::String(model.to_owned()));
        stage.insert(
            "dimensions".to_owned(),
            toml::Value::Integer(i64::from(dims)),
        );
        stage.insert("normalize".to_owned(), toml::Value::Boolean(true));
        stage
    }

    fn rerank_stage(
        provider: &str,
        model: &str,
        window: u32,
    ) -> toml::map::Map<String, toml::Value> {
        let mut stage = toml::map::Map::new();
        stage.insert(
            "provider".to_owned(),
            toml::Value::String(provider.to_owned()),
        );
        stage.insert("model".to_owned(), toml::Value::String(model.to_owned()));
        stage.insert("window".to_owned(), toml::Value::Integer(i64::from(window)));
        stage
    }

    // ---------- scope matrix (FR-8, SC-5) ----------

    #[test]
    fn scope_both_flags_error() {
        let mut args = use_args(UsePurpose::Embed(embed_args("m", None)));
        args.local = true;
        args.global = true;
        let err = resolve_scope(&args).expect_err("both flags");
        assert!(err.to_string().contains("mutually exclusive"), "{err}");
    }

    #[test]
    fn scope_path_with_global_error() {
        let mut args = use_args(UsePurpose::Embed(embed_args("m", None)));
        args.path = Some(PathBuf::from("/tmp"));
        args.global = true;
        let err = resolve_scope(&args).expect_err("path+global");
        assert!(err.to_string().contains("--path"), "{err}");
    }

    #[test]
    fn scope_global_wins() {
        let mut args = use_args(UsePurpose::Embed(embed_args("m", None)));
        args.global = true;
        assert_eq!(resolve_scope(&args).expect("global"), Scope::Global);
    }

    #[test]
    fn scope_inside_project_default_and_local() {
        let dir = tempfile::TempDir::new().expect("tmp");
        std::fs::write(dir.path().join(".docsbase.toml"), "[hybrid]\n").expect("project file");
        let mut args = use_args(UsePurpose::Embed(embed_args("m", None)));
        args.path = Some(dir.path().to_path_buf());
        assert_eq!(
            resolve_scope(&args).expect("default"),
            Scope::Project(dir.path().to_path_buf())
        );
        args.local = true;
        assert_eq!(
            resolve_scope(&args).expect("local"),
            Scope::Project(dir.path().to_path_buf())
        );
    }

    #[test]
    fn scope_outside_project_requires_global() {
        let dir = tempfile::TempDir::new().expect("tmp"); // no .docsbase.toml
        let mut args = use_args(UsePurpose::Embed(embed_args("m", None)));
        args.path = Some(dir.path().to_path_buf());
        let err = resolve_scope(&args).expect_err("outside project");
        assert!(err.to_string().contains("--global"), "{err}");
    }

    // ---------- address parsing / provider resolution (FR-1, FR-2) ----------

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn addressed_registry_model_infers_dims() {
        let cfg = resolve_embed_stage(&embed_args("fastembed/bge-small-en-v1.5", None), true)
            .expect("embed");
        assert_eq!(cfg.provider, crate::hybrid::config::PROVIDER_FASTEMBED);
        assert_eq!(
            cfg.model, "bge-small-en-v1.5",
            "the config keeps the bare model"
        );
        assert_eq!(cfg.dimensions, 384);
        let err = resolve_embed_stage(&embed_args("fastembed/bge-small-en-v1.5", Some(123)), true)
            .expect_err("dims mismatch");
        assert!(err.to_string().contains("registry"), "{err}");
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn rerank_purpose_rejects_embedding_row() {
        let err = resolve_rerank_stage(&rerank_args("fastembed/bge-small-en-v1.5", None), true)
            .expect_err("wrong task");
        assert!(err.to_string().contains("not for rerank"), "{err}");
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn embed_purpose_rejects_rerank_row() {
        let err = resolve_embed_stage(
            &embed_args("fastembed/jina-reranker-v1-turbo-en", None),
            true,
        )
        .expect_err("wrong task");
        assert!(err.to_string().contains("not for embedding"), "{err}");
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn bare_registry_name_suggests_its_address() {
        let err = resolve_embed_stage(&embed_args("bge-small-en-v1.5", None), true)
            .expect_err("bare name");
        let text = err.to_string();
        assert!(text.contains("fastembed/bge-small-en-v1.5"), "{text}");
        assert!(text.contains("providers:"), "{text}");
    }

    #[test]
    fn unknown_provider_is_refused_before_dims() {
        let err = resolve_embed_stage(&embed_args("some/model", Some(128)), true)
            .expect_err("unknown provider");
        assert!(err.to_string().contains("unknown provider"), "{err}");
    }

    #[cfg(feature = "hybrid-remote")]
    #[test]
    fn provider_without_a_catalog_requires_dims() {
        let err = resolve_embed_stage(&embed_args("openrouter/some/model", None), true)
            .expect_err("missing dims");
        assert!(err.to_string().contains("--dims"), "{err}");
        let err = resolve_embed_stage(&embed_args("openrouter/some/model", Some(0)), true)
            .expect_err("zero dims");
        assert!(err.to_string().contains("positive"), "{err}");
        let cfg = resolve_embed_stage(&embed_args("openrouter/some/model", Some(128)), true)
            .expect("explicit dims");
        assert_eq!(cfg.provider, PROVIDER_OPENROUTER);
        assert_eq!(cfg.model, "some/model", "the model keeps its own slashes");
        assert_eq!(cfg.dimensions, 128);
    }

    #[test]
    fn window_default_and_bounds() {
        assert_eq!(
            resolve_window(None).expect("default"),
            DEFAULT_RERANK_WINDOW
        );
        assert_eq!(resolve_window(Some(20)).expect("ok"), 20);
        let err = resolve_window(Some(5)).expect_err("below min");
        assert!(err.to_string().contains("--window"), "{err}");
    }

    // ---------- stage merge / validation ----------

    #[test]
    fn fresh_file_gets_enabled_table() {
        let table = merge_stage(None, "embedding", embedding_stage("fastembed", "bge", 384))
            .expect("merge");
        let hybrid = table.get("hybrid").expect("hybrid table");
        assert_eq!(
            hybrid.get("enabled").and_then(toml::Value::as_bool),
            Some(true)
        );
        let embedding = hybrid.get("embedding").expect("embedding");
        assert_eq!(
            embedding.get("model").and_then(toml::Value::as_str),
            Some("bge")
        );
        assert_eq!(
            embedding
                .get("dimensions")
                .and_then(toml::Value::as_integer),
            Some(384)
        );
    }

    #[test]
    fn untouched_stages_and_ranking_survive() {
        let existing = parse(
            "max_file_size = 1\n[hybrid]\nranking = \"rrf\"\n[hybrid.reranker]\nprovider = \"openrouter\"\nmodel = \"old/r\"\nwindow = 20\n",
        );
        let table = merge_stage(
            Some(&existing),
            "embedding",
            embedding_stage("openrouter", "new/e", 256),
        )
        .expect("merge");
        let hybrid = table.get("hybrid").expect("hybrid table");
        assert_eq!(
            hybrid.get("ranking").and_then(toml::Value::as_str),
            Some("rrf")
        );
        let reranker = hybrid.get("reranker").expect("reranker kept");
        assert_eq!(
            reranker.get("model").and_then(toml::Value::as_str),
            Some("old/r")
        );
        assert_eq!(
            reranker.get("window").and_then(toml::Value::as_integer),
            Some(20)
        );
    }

    #[test]
    fn selected_stage_only_is_written() {
        let existing = parse(
            "[hybrid]\n[hybrid.embedding]\nprovider = \"openrouter\"\nmodel = \"old/e\"\ndimensions = 128\nnormalize = true\n",
        );
        let table = merge_stage(
            Some(&existing),
            "reranker",
            rerank_stage("openrouter", "new/r", 30),
        )
        .expect("merge");
        let hybrid = table.get("hybrid").expect("hybrid table");
        let embedding = hybrid.get("embedding").expect("embedding untouched");
        assert_eq!(
            embedding.get("model").and_then(toml::Value::as_str),
            Some("old/e")
        );
        assert_eq!(
            embedding
                .get("dimensions")
                .and_then(toml::Value::as_integer),
            Some(128)
        );
        let reranker = hybrid.get("reranker").expect("reranker set");
        assert_eq!(
            reranker.get("window").and_then(toml::Value::as_integer),
            Some(30)
        );
    }

    #[test]
    fn preserved_stages_validated() {
        let zero_dims = parse(
            "[hybrid]\n[hybrid.embedding]\nprovider = \"openrouter\"\nmodel = \"m/e\"\ndimensions = 0\n",
        );
        let err = merge_stage(
            Some(&zero_dims),
            "reranker",
            rerank_stage("openrouter", "m/r", 20),
        )
        .expect_err("stale preserved dims");
        assert!(err.to_string().contains("models use embed"), "{err}");

        let bogus_ranking = parse("[hybrid]\nranking = \"bogus\"\n");
        let err = merge_stage(
            Some(&bogus_ranking),
            "embedding",
            embedding_stage("openrouter", "m/e", 128),
        )
        .expect_err("unknown preserved ranking");
        assert!(err.to_string().contains("ranking"), "{err}");
    }

    #[test]
    fn free_routes_get_a_privacy_note() {
        let free =
            parse("[hybrid]\n[hybrid.embedding]\nmodel = \"nvidia/nemotron-3.5-embed-1b:free\"\n");
        let note = free_route_note(&free).expect("free route noted");
        assert!(note.contains("train on prompts"), "{note}");
        let paid = parse("[hybrid]\n[hybrid.embedding]\nmodel = \"qwen/qwen3-embedding-8b\"\n");
        assert!(free_route_note(&paid).is_none(), "paid route stays silent");
        assert!(free_route_note(&parse("[other]\n")).is_none());
    }

    // ---------- writes ----------

    #[test]
    fn v2_locked_write_preserves_the_other_stage_and_refuses_invalid_inheritance() {
        let env = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let target = project.path().join(".docsbase.toml");
        std::fs::write(
            env.path().join("config.toml"),
            "config_version=2\nhybrid=true\n",
        )
        .unwrap();
        with_envs(
            &[
                ("DOCSBASE_CONFIG_DIR", env.path()),
                ("DOCSBASE_DATA_DIR", env.path()),
            ],
            || {
                // The explicit false reset must keep the reranker disabled even
                // though the outer configuration has one.
                std::fs::write(&target, "config_version=2\nhybrid=false\n").unwrap();
                let stage = || embedding_stage("openrouter", "new/e", 256);
                apply_stage_locked(&target, "embedding", stage()).unwrap();
                let resolved =
                    crate::config::Config::load_from(env.path(), Some(project.path())).unwrap();
                assert_eq!(resolved.hybrid_cfg.embedding.unwrap().model, "new/e");
                assert!(resolved.hybrid_cfg.reranker.is_none());
                let source = "config_version=2\n[hybrid.reranker]\nwindow=0\n";
                std::fs::write(&target, source).unwrap();
                assert!(apply_stage_locked(&target, "embedding", stage()).is_err());
                assert_eq!(std::fs::read_to_string(&target).unwrap(), source);
            },
        );
    }

    #[test]
    fn project_write_roundtrip_keeps_unrelated_keys_and_other_stage() {
        let _env_guard = env_guard();
        let dir = tempfile::TempDir::new().expect("tmp");
        let path = dir.path().join(".docsbase.toml");
        std::fs::write(
            &path,
            "max_file_size = 1\n[hybrid]\nranking = \"rrf\"\n[hybrid.reranker]\nprovider = \"openrouter\"\nmodel = \"old/r\"\nwindow = 20\n",
        )
        .expect("seed");
        apply_stage_locked(
            &path,
            "embedding",
            embedding_stage("openrouter", "new/e", 256),
        )
        .expect("write under the default lock policy");
        let reloaded: toml::Value =
            toml::from_str(&std::fs::read_to_string(&path).expect("read back")).expect("reparse");
        assert_eq!(
            reloaded
                .get("max_file_size")
                .and_then(toml::Value::as_integer),
            Some(1),
            "unrelated keys survive"
        );
        let hybrid = reloaded.get("hybrid").expect("hybrid table");
        assert_eq!(
            hybrid.get("ranking").and_then(toml::Value::as_str),
            Some("rrf")
        );
        let embedding = hybrid.get("embedding").expect("embedding written");
        assert_eq!(
            embedding.get("model").and_then(toml::Value::as_str),
            Some("new/e")
        );
        assert_eq!(
            embedding
                .get("dimensions")
                .and_then(toml::Value::as_integer),
            Some(256)
        );
        let reranker = hybrid.get("reranker").expect("reranker untouched");
        assert_eq!(
            reranker.get("model").and_then(toml::Value::as_str),
            Some("old/r")
        );
        assert_eq!(
            reranker.get("window").and_then(toml::Value::as_integer),
            Some(20)
        );
    }

    #[test]
    fn concurrent_global_writers_both_survive() {
        use std::sync::mpsc;
        use std::time::Duration;

        let _env_guard = env_guard();
        let watchdog = Duration::from_mins(5);
        let dir = tempfile::TempDir::new().expect("tmp");
        let path = dir.path().join("config.toml");
        let seed = "max_file_size = 1\n[providers.fastembed]\nenabled = true\n[hybrid]\nranking = \"rrf\"\n";
        std::fs::write(&path, seed).expect("seed");
        let (contended, observe_contention) = mpsc::channel();
        let (resume, proceed) = mpsc::channel();
        let (completed, observe_completion) = mpsc::channel();

        // A owns the real lock but cannot publish until B has tried it.
        let writer_b = crate::config::paths::with_config_write_lock(&path, || {
            let current = read_edit_base(&path)?;
            let table = merge_stage(
                current.as_ref(),
                "embedding",
                embedding_stage("fastembed", "bge", 384),
            )?;
            let path_b = path.clone();
            let writer_b = std::thread::spawn(move || {
                let mut waiting = false;
                let result = apply_stage_locked_with_wait(
                    &path_b,
                    "reranker",
                    rerank_stage("fastembed", "jina", 50),
                    |_| {
                        assert!(!waiting, "B must acquire after A releases the lock");
                        waiting = true;
                        contended.send(()).expect("ack contention");
                        // Sender drop also releases this gate if A panics.
                        proceed.recv_timeout(watchdog).expect("A released its lock");
                    },
                );
                let _ = completed.send(());
                result
            });
            observe_contention
                .recv_timeout(watchdog)
                .expect("B must contend before A publishes");
            assert_eq!(read_edit_base(&path)?, Some(parse(seed)));
            write_project_toml(&path, current.as_ref(), &table)?;
            Ok(writer_b)
        })
        .expect("writer A");
        // with_config_write_lock has returned: A's OS guard is now gone.
        resume.send(()).expect("resume B");
        observe_completion
            .recv_timeout(watchdog)
            .expect("B completes");
        let finalized = writer_b.join().expect("join B").expect("writer B");
        let expected = parse(
            "max_file_size = 1\n[providers.fastembed]\nenabled = true\n[hybrid]\nenabled = true\nranking = \"rrf\"\n[hybrid.embedding]\nprovider = \"fastembed\"\nmodel = \"bge\"\ndimensions = 384\nnormalize = true\n[hybrid.reranker]\nprovider = \"fastembed\"\nmodel = \"jina\"\nwindow = 50\n",
        );
        assert_eq!(
            read_edit_base(&path).expect("read back"),
            Some(expected.clone()),
            "both complete stages and unrelated config must survive contention"
        );
        assert_eq!(finalized.get("hybrid"), expected.get("hybrid"));
    }

    #[test]
    fn contended_model_write_refuses_a_new_oversized_source() {
        use std::sync::mpsc;
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let initial = "config_version=2\n";
        std::fs::write(&path, initial).unwrap();
        let padding = usize::try_from(crate::limits::MAX_STATE_BYTES).unwrap();
        let oversized = format!("{initial}#{}", " ".repeat(padding));
        let watchdog = Duration::from_mins(1);
        with_env("DOCSBASE_DATA_DIR", dir.path(), || {
            let (contended, observe_contention) = mpsc::channel();
            let (resume, proceed) = mpsc::channel();
            let writer = crate::config::paths::with_config_write_lock(&path, || {
                let path = path.clone();
                let worker_path = path.clone();
                let writer = std::thread::spawn(move || {
                    apply_stage_locked_with_wait(
                        &worker_path,
                        "embedding",
                        embedding_stage("openrouter", "new/e", 256),
                        |_| {
                            contended.send(()).expect("ack contention");
                            proceed.recv_timeout(watchdog).expect("resume writer");
                        },
                    )
                });
                observe_contention
                    .recv_timeout(watchdog)
                    .expect("writer waits");
                std::fs::write(path, &oversized)?;
                Ok(writer)
            })
            .expect("replace config under lock");
            resume.send(()).expect("source replaced");
            let error = writer.join().unwrap().expect_err("refuse latest source");
            assert!(
                error.to_string().contains("over the trusted byte limit"),
                "{error}"
            );
            assert_eq!(std::fs::read(&path).unwrap(), oversized.as_bytes());
            assert!(!path.with_extension("toml.tmp").exists());
        });
    }

    #[test]
    fn global_write_preserves_providers_and_unrelated_sections() {
        let dir = tempfile::TempDir::new().expect("tmp");
        let config = dir.path().join("config.toml");
        std::fs::write(
            &config,
            "max_file_size = 1\n[providers.fastembed]\nenabled = true\n",
        )
        .expect("seed");
        let existing = read_edit_document(&config).expect("read").expect("some");
        let table = merge_stage(None, "embedding", embedding_stage("fastembed", "bge", 384))
            .expect("merge");
        with_env("DOCSBASE_CONFIG_DIR", dir.path(), || {
            write_global_toml(Some(&existing), &table).expect("write");
            let reloaded = parse(&std::fs::read_to_string(&config).expect("read back"));
            assert_eq!(
                reloaded
                    .get("max_file_size")
                    .and_then(toml::Value::as_integer),
                Some(1),
                "unrelated sections survive"
            );
            assert!(reloaded.get("providers").is_some(), "[providers] survives");
            let providers = reloaded.get("providers").expect("providers");
            assert_eq!(
                providers
                    .get("fastembed")
                    .and_then(|entry| entry.get("enabled"))
                    .and_then(toml::Value::as_bool),
                Some(true)
            );
            let hybrid = reloaded.get("hybrid").expect("hybrid table");
            assert_eq!(
                hybrid
                    .get("embedding")
                    .and_then(|embedding| embedding.get("dimensions"))
                    .and_then(toml::Value::as_integer),
                Some(384)
            );
            assert!(hybrid.get("reranker").is_none(), "other stage untouched");
        });
    }

    #[test]
    fn first_global_stage_write_creates_v2_runtime_config() {
        let dir = tempfile::tempdir().unwrap();
        let config_dir = dir.path().join("nested").join("config");
        let target = config_dir.join("config.toml");
        with_env("DOCSBASE_DATA_DIR", dir.path(), || {
            apply_stage_locked(
                &target,
                "embedding",
                embedding_stage("openrouter", "new/e", 256),
            )
            .unwrap();
            let text = std::fs::read_to_string(&target).unwrap();
            let document: toml::Table = toml::from_str(&text).unwrap();
            assert_eq!(document["config_version"].as_integer(), Some(2));
            let resolved = crate::config::Config::global_from(&config_dir).unwrap();
            assert!(resolved.vector_store.is_some());
            assert_eq!(resolved.hybrid_cfg.embedding.unwrap().model, "new/e");
        });
    }

    // ---------- fastembed offline probe (FR-8, SC-5) ----------

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn fastembed_probe_missing_runtime_gives_connect_hint() {
        let dir = tempfile::TempDir::new().expect("tmp");
        with_env("DOCSBASE_CONFIG_DIR", dir.path(), || {
            let provider =
                crate::hybrid::provider::provider(crate::hybrid::config::PROVIDER_FASTEMBED)
                    .expect("fastembed");
            let cfg = crate::hybrid::EmbeddingCfg {
                provider: crate::hybrid::config::PROVIDER_FASTEMBED.to_owned(),
                model: "bge-small-en-v1.5".to_owned(),
                dimensions: 384,
                normalize: true,
            };
            let err = provider.probe_embedding(&cfg).expect_err("no runtime");
            assert!(err.to_string().contains("connect fastembed"), "{err}");
        });
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn fastembed_probe_uncached_model_gives_fetch_hint() {
        let dir = tempfile::TempDir::new().expect("tmp");
        let runtime = dir.path().join("libonnxruntime.so");
        std::fs::write(&runtime, b"fake").expect("touch");
        let config = dir.path().join("config.toml");
        // TOML basic strings treat `\` as an escape: a raw Windows path
        // (`C:\Users\...`) makes the file unparsable ("too few unicode value
        // digits", CI run 40895556715). Forward slashes keep the path valid
        // for both TOML and the Windows filesystem.
        let runtime_toml = runtime.to_string_lossy().replace('\\', "/");
        std::fs::write(
            &config,
            format!("[providers.fastembed]\nenabled = true\nruntime_path = \"{runtime_toml}\"\n"),
        )
        .expect("seed");
        // Isolate both the config dir AND the model cache: the real user
        // cache may already contain a fetched copy (live T8 runs).
        let cache = tempfile::TempDir::new().expect("tmp");
        with_envs(
            &[
                ("DOCSBASE_CONFIG_DIR", dir.path()),
                ("DOCSBASE_CACHE_DIR", cache.path()),
            ],
            || {
                let provider =
                    crate::hybrid::provider::provider(crate::hybrid::config::PROVIDER_FASTEMBED)
                        .expect("fastembed");
                let cfg = crate::hybrid::EmbeddingCfg {
                    provider: crate::hybrid::config::PROVIDER_FASTEMBED.to_owned(),
                    model: "bge-small-en-v1.5".to_owned(),
                    dimensions: 384,
                    normalize: true,
                };
                let err = provider.probe_embedding(&cfg).expect_err("not fetched");
                assert!(err.to_string().contains("models fetch"), "{err}");
            },
        );
    }

    // ---------- OpenRouter single-shot probe (FR-8, SC-5) ----------

    /// Test adapter: the CLI no longer owns the probe, so the fake-transport
    /// tests drive the provider helpers directly through this shim.
    #[cfg(feature = "hybrid-remote")]
    fn probe_openrouter_singleshot_with(
        transport: &dyn crate::hybrid::wire::Transport,
        model: &str,
        dims: Option<u32>,
        window: Option<u32>,
    ) -> crate::error::Result<()> {
        if let Some(dims) = dims {
            crate::hybrid::openrouter::probe_embedding_with(transport, model, dims)?;
        }
        if window.is_some() {
            crate::hybrid::openrouter::probe_reranker_with(transport, model)?;
        }
        Ok(())
    }

    #[cfg(feature = "hybrid-remote")]
    struct ProbeFake {
        embed_status: u16,
        embed_body: String,
        rerank_status: u16,
        rerank_body: String,
        fail_transport: bool,
        calls: Mutex<Vec<(String, String)>>,
    }

    #[cfg(feature = "hybrid-remote")]
    impl Transport for ProbeFake {
        fn post_json(
            &self,
            url: &str,
            _headers: &[(String, String)],
            body: &str,
        ) -> crate::error::Result<TransportResponse> {
            self.calls
                .lock()
                .expect("calls")
                .push((url.to_owned(), body.to_owned()));
            if self.fail_transport {
                return Err(Error::internal("connection reset at private-host"));
            }
            let (status, body) = if url.contains("/embeddings") {
                (self.embed_status, &self.embed_body)
            } else {
                (self.rerank_status, &self.rerank_body)
            };
            Ok(TransportResponse {
                status,
                body: body.clone(),
                retry_after: None,
            })
        }

        fn get_json(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> crate::error::Result<TransportResponse> {
            Err(Error::internal("GET not used by the probe"))
        }
    }

    #[cfg(feature = "hybrid-remote")]
    fn embed_ok_body(dims: u32) -> String {
        serde_json::json!({ "data": [{ "embedding": vec![0.0f32; dims as usize] }] }).to_string()
    }

    #[cfg(feature = "hybrid-remote")]
    #[test]
    fn openrouter_probe_embed_ok() {
        let fake = ProbeFake {
            embed_status: 200,
            embed_body: embed_ok_body(128),
            rerank_status: 200,
            rerank_body: String::new(),
            fail_transport: false,
            calls: Mutex::new(Vec::new()),
        };
        with_env("OPENROUTER_API_KEY", "k", || {
            let model = "m/e";
            let dims = Some(128);
            let window = None;
            probe_openrouter_singleshot_with(&fake, model, dims, window).expect("probe ok");
            let calls = fake.calls.lock().expect("calls");
            assert_eq!(calls.len(), 1, "one embed call");
            let (url, body) = &calls[0];
            assert!(url.contains("/embeddings"), "{url}");
            let payload: serde_json::Value = serde_json::from_str(body).expect("json");
            assert_eq!(payload["model"], "m/e");
            assert_eq!(payload["input"][0], "docsbase probe");
            assert_eq!(payload["input_type"], "search_document");
            assert_eq!(payload["dimensions"], 128);
        });
    }

    #[cfg(feature = "hybrid-remote")]
    #[test]
    fn openrouter_probe_both_stages_single_shot_each() {
        let fake = ProbeFake {
            embed_status: 200,
            embed_body: embed_ok_body(128),
            rerank_status: 200,
            rerank_body: serde_json::json!({
                "results": [
                    { "index": 0, "relevance_score": 0.9 },
                    { "index": 1, "relevance_score": 0.1 },
                ]
            })
            .to_string(),
            fail_transport: false,
            calls: Mutex::new(Vec::new()),
        };
        with_env("OPENROUTER_API_KEY", "k", || {
            let model = "m/e";
            let dims = Some(128);
            let window = Some(50);
            probe_openrouter_singleshot_with(&fake, model, dims, window).expect("probe ok");
        });
        let calls = fake.calls.lock().expect("calls");
        assert_eq!(calls.len(), 2, "one embed + one rerank");
        let (embed_url, embed_body) = &calls[0];
        assert!(embed_url.contains("/embeddings"), "{embed_url}");
        let embed_payload: serde_json::Value = serde_json::from_str(embed_body).expect("json");
        assert_eq!(embed_payload["model"], "m/e");
        assert_eq!(embed_payload["input"][0], "docsbase probe");
        assert_eq!(embed_payload["dimensions"], 128);
        let (rerank_url, rerank_body) = &calls[1];
        assert_eq!(rerank_url, "https://openrouter.ai/api/v1/rerank");
        let rerank_payload: serde_json::Value = serde_json::from_str(rerank_body).expect("json");
        assert_eq!(rerank_payload["model"], "m/e");
        assert_eq!(rerank_payload["query"], "docsbase");
        assert_eq!(
            rerank_payload["documents"],
            serde_json::json!(["probe", "docsbase"])
        );
        assert_eq!(rerank_payload["top_n"], 2);
    }

    #[cfg(feature = "hybrid-remote")]
    #[test]
    fn openrouter_probe_rejects_missing_or_duplicate_scores_without_retry() {
        let score = serde_json::json!({ "index": 0, "relevance_score": 0.9 });
        for results in [vec![&score], vec![&score, &score]] {
            let fake = ProbeFake {
                embed_status: 200,
                embed_body: String::new(),
                rerank_status: 200,
                rerank_body: serde_json::json!({ "results": results }).to_string(),
                fail_transport: false,
                calls: Mutex::new(Vec::new()),
            };
            with_env("OPENROUTER_API_KEY", "k", || {
                probe_openrouter_singleshot_with(&fake, "m/r", None, Some(50))
                    .expect_err("no score for the second document");
            });
            assert_eq!(fake.calls.lock().expect("calls").len(), 1);
        }
    }

    #[cfg(feature = "hybrid-remote")]
    #[test]
    fn openrouter_probe_distinguishes_model_failures_without_echoing_provider_text() {
        let degraded = r#"{"error":{"code":400,"message":"Provider returned error","metadata":{"raw":"DEGRADED function cannot be invoked private-input"}}}"#;
        let rejected = r#"{"error":{"message":"bad dimensions private-input"}}"#;
        let oversized = format!("{degraded}{}", " ".repeat(64 * 1024));
        for (status, body, hint) in [
            (400, degraded, "model unavailable"),
            (
                400,
                r#"{"error":{"message":"DEGRADED function cannot be invoked"}}"#,
                "model unavailable",
            ),
            (
                400,
                r#"{"error":{"code":"model_not_found"}}"#,
                "model unavailable",
            ),
            (400, rejected, "invalid request"),
            (400, oversized.as_str(), "invalid request"),
            (400, "private-input", "invalid request"),
            (401, degraded, "OPENROUTER_API_KEY"),
            (402, rejected, "credits"),
            (403, rejected, "permission"),
            (404, rejected, "model unavailable"),
            (413, rejected, "too large"),
            (429, degraded, "rate limit"),
            (503, rejected, "provider unavailable"),
            (504, rejected, "timed out"),
            (418, rejected, "unexpected"),
        ] {
            let fake = ProbeFake {
                embed_status: status,
                embed_body: body.into(),
                rerank_status: status,
                rerank_body: body.into(),
                fail_transport: false,
                calls: Mutex::new(Vec::new()),
            };
            with_env("OPENROUTER_API_KEY", "private-key", || {
                for (stage, dims, window) in
                    [("embed", Some(128), None), ("rerank", None, Some(50))]
                {
                    let err = probe_openrouter_singleshot_with(&fake, "m/test", dims, window)
                        .expect_err("probe must fail");
                    assert!(matches!(err, Error::Admission { .. }));
                    let text = err.to_string();
                    assert!(
                        text.contains(stage) && text.contains(&format!("HTTP {status}")),
                        "{text}"
                    );
                    assert!(text.contains(hint), "{text}");
                    assert!(!text.contains("private-") && !text.contains("network"));
                }
            });
            assert_eq!(fake.calls.lock().expect("calls").len(), 2);
        }
    }

    #[cfg(feature = "hybrid-remote")]
    #[test]
    fn openrouter_probe_401_is_admission_check_key() {
        let fake = ProbeFake {
            embed_status: 401,
            embed_body: "{}".to_owned(),
            rerank_status: 200,
            rerank_body: String::new(),
            fail_transport: false,
            calls: Mutex::new(Vec::new()),
        };
        with_env("OPENROUTER_API_KEY", "k", || {
            let model = "m/e";
            let dims = Some(128);
            let window = None;
            let err =
                probe_openrouter_singleshot_with(&fake, model, dims, window).expect_err("401");
            assert!(err.to_string().contains("OPENROUTER_API_KEY"), "{err}");
        });
    }

    #[cfg(feature = "hybrid-remote")]
    #[test]
    fn openrouter_probe_transport_error_is_admission_retry() {
        let fake = ProbeFake {
            embed_status: 0,
            embed_body: String::new(),
            rerank_status: 0,
            rerank_body: String::new(),
            fail_transport: true,
            calls: Mutex::new(Vec::new()),
        };
        with_env("OPENROUTER_API_KEY", "k", || {
            let model = "m/e";
            let dims = Some(128);
            let window = None;
            let err = probe_openrouter_singleshot_with(&fake, model, dims, window)
                .expect_err("transport");
            let text = err.to_string();
            assert!(text.contains("network") && text.contains("retry"), "{text}");
            assert!(!text.contains("private-host"));
        });
        assert_eq!(fake.calls.lock().expect("calls").len(), 1);
    }

    #[cfg(feature = "hybrid-remote")]
    #[test]
    fn openrouter_probe_wrong_width_is_internal() {
        let fake = ProbeFake {
            embed_status: 200,
            embed_body: embed_ok_body(64), // width 64, spec says 128
            rerank_status: 200,
            rerank_body: String::new(),
            fail_transport: false,
            calls: Mutex::new(Vec::new()),
        };
        with_env("OPENROUTER_API_KEY", "k", || {
            let model = "m/e";
            let dims = Some(128);
            let window = None;
            probe_openrouter_singleshot_with(&fake, model, dims, window)
                .expect_err("width mismatch");
        });
    }

    #[cfg(feature = "hybrid-remote")]
    #[test]
    fn openrouter_probe_missing_or_invalid_key_is_admission_before_transport() {
        let fake = ProbeFake {
            embed_status: 200,
            embed_body: embed_ok_body(128),
            rerank_status: 200,
            rerank_body: String::new(),
            fail_transport: false,
            calls: Mutex::new(Vec::new()),
        };
        let check_probes = || {
            for (model, dims, window) in [("m/e", Some(128), None), ("m/r", None, Some(50))] {
                let err = probe_openrouter_singleshot_with(&fake, model, dims, window)
                    .expect_err("invalid key");
                assert!(matches!(err, Error::Admission { .. }));
                assert!(err.to_string().contains("OPENROUTER_API_KEY"));
                assert!(!err.to_string().contains("invalid-token"));
            }
        };
        without_env("OPENROUTER_API_KEY", check_probes);
        with_env("OPENROUTER_API_KEY", "invalid-token\n", check_probes);
        assert!(fake.calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn repin_embedding_note_on_change_and_first_pin() {
        let existing = parse(
            "[hybrid]\n[hybrid.embedding]\nprovider = \"openrouter\"\nmodel = \"m/e\"\ndimensions = 128\nnormalize = true\n",
        );
        let changed = merge_stage(
            Some(&existing),
            "embedding",
            embedding_stage("openrouter", "m/e", 256),
        )
        .expect("merge");
        let note = repin_embedding_note(Some(&existing), &changed).expect("pin changed");
        assert!(note.contains("re-embedded"), "{note}");
        assert!(note.contains("ANN"), "{note}");

        let same = merge_stage(
            Some(&existing),
            "embedding",
            embedding_stage("openrouter", "m/e", 128),
        )
        .expect("merge");
        assert!(
            repin_embedding_note(Some(&existing), &same).is_none(),
            "same pin silent"
        );

        let first = merge_stage(None, "embedding", embedding_stage("openrouter", "m/e", 128))
            .expect("merge");
        let note = repin_embedding_note(None, &first).expect("first pin");
        assert!(note.contains("backfill"), "{note}");
    }

    // ---------- models remove (FR-7) ----------

    #[cfg(feature = "hybrid-local")]
    fn remove_args(name: &str, force: bool) -> RemoveArgs {
        RemoveArgs {
            name: name.to_owned(),
            force,
        }
    }

    #[cfg(feature = "hybrid-local")]
    fn seed_model_cache(root: &Path, name: &str) -> PathBuf {
        // Use the registry's real pinned revision (remove keys on it).
        let revision = crate::hybrid::models::entry(name)
            .expect("registry")
            .revision;
        let model_dir = root.join("models").join(name).join(revision);
        std::fs::create_dir_all(&model_dir).expect("create model dir");
        std::fs::write(model_dir.join("model.onnx"), b"fake").expect("file");
        model_dir
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_sweeps_staging_backup_containers_but_not_prefix_collisions() {
        // Round-5 F2/deepseek F2: remove must reclaim orphaned sibling
        // containers (exact name) and leave prefix-colliding models alone.
        let dir = tempfile::TempDir::new().expect("tmp");
        let model_dir = seed_model_cache(dir.path(), "bge-small-en-v1.5");
        // Containers live under `<cache>/models` (one level above the
        // model root).
        let parent = model_dir
            .parent()
            .and_then(std::path::Path::parent)
            .expect("models dir");
        let staging_c = parent.join(".staging").join("bge-small-en-v1.5");
        let backup_c = parent.join(".old").join("bge-small-en-v1.5");
        let collision = parent
            .join(".staging")
            .join("bge-small-en-v1.5-extra")
            .join("live-1");
        std::fs::create_dir_all(staging_c.join("stale-1")).expect("staging orphan");
        std::fs::create_dir_all(backup_c.join("stale-2")).expect("backup orphan");
        std::fs::create_dir_all(&collision).expect("collision");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false)).expect("remove");
        });
        assert!(!model_dir.exists(), "root removed");
        assert!(!staging_c.exists(), "staging container swept");
        assert!(!backup_c.exists(), "backup container swept");
        assert!(collision.exists(), "prefix-colliding container survives");
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_cleans_orphan_containers_without_root() {
        // Round-5 deepseek F5: root gone but containers remain (killed
        // remove) — remove must still reclaim them instead of "not
        // fetched".
        let dir = tempfile::TempDir::new().expect("tmp");
        let parent = dir.path().join("models");
        let staging_c = parent.join(".staging").join("bge-small-en-v1.5");
        let backup_c = parent.join(".old").join("bge-small-en-v1.5");
        std::fs::create_dir_all(staging_c.join("stale-1")).expect("staging orphan");
        std::fs::create_dir_all(backup_c.join("stale-2")).expect("backup orphan");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false)).expect("cleanup");
        });
        assert!(!staging_c.exists(), "staging container cleaned");
        assert!(!backup_c.exists(), "backup container cleaned");
        // The root remove_cmd had to create in order to take the lock is
        // gone again — otherwise the orphan-only path would leave an empty
        // model root behind (round-5 F5).
        assert!(
            !parent.join("bge-small-en-v1.5").exists(),
            "temporary root removed"
        );
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_deletes_all_cached_revisions_including_stale() {
        let dir = tempfile::TempDir::new().expect("tmp");
        let pinned = seed_model_cache(dir.path(), "bge-small-en-v1.5");
        // A stale revision from an older registry pin (must also go).
        let stale = pinned.parent().expect("parent").join("oldrev");
        std::fs::create_dir_all(&stale).expect("create stale rev");
        std::fs::write(stale.join("model.onnx"), b"x").expect("file");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false)).expect("remove");
        });
        assert!(!pinned.exists(), "pinned revision removed");
        assert!(!stale.exists(), "stale revision removed too");
        assert!(
            !pinned.parent().expect("parent").exists(),
            "model dir removed"
        );
    }
    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_stale_only_revisions_succeeds() {
        let dir = tempfile::TempDir::new().expect("tmp");
        // Registry bump: pinned revision absent, only a stale one remains.
        let stale = dir
            .path()
            .join("models")
            .join("bge-small-en-v1.5")
            .join("oldrev");
        std::fs::create_dir_all(&stale).expect("create stale rev");
        std::fs::write(stale.join("model.onnx"), b"x").expect("file");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false))
                .expect("remove stale-only");
        });
        assert!(!stale.exists(), "stale revision removed");
        assert!(
            !stale.parent().expect("parent").exists(),
            "model dir removed"
        );
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_unlocked_succeeds() {
        let dir = tempfile::TempDir::new().expect("tmp");
        let model_dir = seed_model_cache(dir.path(), "bge-small-en-v1.5");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false)).expect("remove");
        });
        assert!(!model_dir.exists(), "model cache removed");
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_refuses_when_locked_then_succeeds_after_drop() {
        let dir = tempfile::TempDir::new().expect("tmp");
        let model_dir = seed_model_cache(dir.path(), "bge-small-en-v1.5");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            // The exact shared guard T4/T5 instances hold for their lifetime.
            let guard = crate::hybrid::local::take_shared_lock(&model_dir).expect("shared lock");
            let err = remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false))
                .expect_err("refused while loaded");
            assert!(err.to_string().contains("in use"), "{err}");
            drop(guard);
            remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false))
                .expect("remove after drop");
        });
        assert!(!model_dir.exists(), "removed after guard drop");
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_force_when_locked() {
        let dir = tempfile::TempDir::new().expect("tmp");
        let model_dir = seed_model_cache(dir.path(), "bge-small-en-v1.5");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            let _guard = crate::hybrid::local::take_shared_lock(&model_dir).expect("shared lock");
            remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", true)).expect("force remove");
        });
        assert!(!model_dir.exists(), "force removal deletes anyway");
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_refuses_when_fetch_inflight_on_staging() {
        // Round-2 D3: a first fetch installs into a sibling staging
        // container while holding the model-root lock exclusively; a
        // concurrent remove must be refused (never delete the in-flight
        // download) even though no revision dir exists yet.
        let dir = tempfile::TempDir::new().expect("tmp");
        let model_dir = dir.path().join("models").join("bge-small-en-v1.5");
        std::fs::create_dir_all(&model_dir).expect("create model dir");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            let lock_path = model_dir.join(".lock");
            let file = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(&lock_path)
                .expect("lock open");
            let lock: &'static mut fd_lock::RwLock<std::fs::File> =
                Box::leak(Box::new(fd_lock::RwLock::new(file)));
            let _in_flight = lock.try_write().expect("fetch holds exclusive");
            let err = remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false))
                .expect_err("refused while fetch in flight");
            assert!(err.to_string().contains("in use"), "{err}");
        });
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_refuses_when_stale_revision_locked() {
        let dir = tempfile::TempDir::new().expect("tmp");
        let model_dir = seed_model_cache(dir.path(), "bge-small-en-v1.5");
        // A stale revision from an older registry pin, currently loaded.
        let stale = model_dir.parent().expect("parent").join("oldrev");
        std::fs::create_dir_all(&stale).expect("create stale rev");
        std::fs::write(stale.join("model.onnx"), b"x").expect("file");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            let guard = crate::hybrid::local::take_shared_lock(&stale).expect("shared lock");
            let err = remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false))
                .expect_err("refused while stale revision loaded");
            assert!(err.to_string().contains("in use"), "{err}");
            drop(guard);
            remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false))
                .expect("remove after drop");
        });
        assert!(!model_dir.exists(), "removed after guard drop");
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_force_when_stale_revision_locked() {
        let dir = tempfile::TempDir::new().expect("tmp");
        let model_dir = seed_model_cache(dir.path(), "bge-small-en-v1.5");
        let stale = model_dir.parent().expect("parent").join("oldrev");
        std::fs::create_dir_all(&stale).expect("create stale rev");
        std::fs::write(stale.join("model.onnx"), b"x").expect("file");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            let _guard = crate::hybrid::local::take_shared_lock(&stale).expect("shared lock");
            remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", true)).expect("force remove");
        });
        assert!(
            !model_dir.exists(),
            "force removal deletes stale-locked rev anyway"
        );
    }

    #[cfg(feature = "hybrid-local")]
    #[test]
    fn remove_not_fetched_is_admission() {
        let dir = tempfile::TempDir::new().expect("tmp");
        with_env("DOCSBASE_CACHE_DIR", dir.path(), || {
            let err = remove_cmd(&remove_args("fastembed/bge-small-en-v1.5", false))
                .expect_err("not fetched");
            assert!(err.to_string().contains("not fetched"), "{err}");
        });
    }
}
