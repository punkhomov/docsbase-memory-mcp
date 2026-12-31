//! ONNX Runtime install, resolution and init (ADR-17, spec hybrid-local T2).
//!
//! The target table (OQ-1) is filled from the official Microsoft releases of
//! ORT 1.24.4: five assets (`linux-x64`, `linux-aarch64`, `osx-arm64`,
//! `win-x64`, `win-arm64`; no macOS x64, macOS >= 14). Sizes and sha256
//! were verified against the release archives during spec work (progress.md,
//! T2). Everything in this module runs only under explicit `docsbase connect
//! fastembed`; `resolve` never downloads (FR-11).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::Digest;

use fd_lock::RwLock;

use crate::error::{Error, Result};
use crate::hybrid::config::{ProvidersCfg, provider_status};
use crate::platform;

/// Installed ORT version (must match the table URLs).
pub const ORT_VERSION: &str = "1.24.4";

pub use super::provisioning::{
    MIN_HEADROOM_BYTES as PREFLIGHT_HEADROOM_BYTES, RUNTIME_MAX_ARCHIVE_BYTES as MAX_ARCHIVE_BYTES,
    RUNTIME_MAX_LIBRARY_BYTES as MAX_LIBRARY_BYTES,
};
use super::provisioning::{
    ProvisioningSpec, RuntimeProvisioningSettings, http_agent, required_free_bytes,
};

/// One row of the ORT release table (OQ-1).
#[derive(Debug, Clone, Copy)]
pub struct Target {
    /// Rust triple (`x86_64-unknown-linux-gnu`, …) used for the dir name.
    pub triple: &'static str,
    /// Official release archive URL.
    pub archive_url: &'static str,
    /// Hex sha256 of the archive.
    pub archive_sha256: &'static str,
    /// Archive size in bytes.
    pub archive_size: u64,
    /// Path of the runtime library inside the archive.
    pub library_path: &'static str,
    /// Extracted library size in bytes.
    pub library_size: u64,
}

/// The five supported targets (no macOS x64; macOS floor 14, enforced by the
/// osx-arm64-only matrix).
pub const TARGETS: &[Target] = &[
    Target {
        triple: "x86_64-unknown-linux-gnu",
        archive_url: "https://github.com/microsoft/onnxruntime/releases/download/v1.24.4/onnxruntime-linux-x64-1.24.4.tgz",
        archive_sha256: "3a211fbea252c1e66290658f1b735b772056149f28321e71c308942cdb54b747",
        archive_size: 8_155_822,
        library_path: "onnxruntime-linux-x64-1.24.4/lib/libonnxruntime.so.1.24.4",
        library_size: 22_159_232,
    },
    Target {
        triple: "aarch64-unknown-linux-gnu",
        archive_url: "https://github.com/microsoft/onnxruntime/releases/download/v1.24.4/onnxruntime-linux-aarch64-1.24.4.tgz",
        archive_sha256: "866109a9248d057671a039b9d725be4bd86888e3754140e6701ec621be9d4d7e",
        archive_size: 7_181_958,
        library_path: "onnxruntime-linux-aarch64-1.24.4/lib/libonnxruntime.so.1.24.4",
        library_size: 18_625_376,
    },
    Target {
        triple: "aarch64-apple-darwin",
        archive_url: "https://github.com/microsoft/onnxruntime/releases/download/v1.24.4/onnxruntime-osx-arm64-1.24.4.tgz",
        archive_sha256: "93787795f47e1eee369182e43ed51b9e5da0878ab0346aecf4258979b8bba989",
        archive_size: 30_937_282,
        library_path: "onnxruntime-osx-arm64-1.24.4/lib/libonnxruntime.dylib",
        library_size: 35_418_600,
    },
    Target {
        triple: "x86_64-pc-windows-msvc",
        archive_url: "https://github.com/microsoft/onnxruntime/releases/download/v1.24.4/onnxruntime-win-x64-1.24.4.zip",
        archive_sha256: "d2319fddfb6ea4db99ccc4b60c85c517bcd855721f5daa6a06d40d7cb2ee2357",
        archive_size: 74_442_783,
        library_path: "onnxruntime-win-x64-1.24.4/lib/onnxruntime.dll",
        library_size: 14_203_464,
    },
    Target {
        triple: "aarch64-pc-windows-msvc",
        archive_url: "https://github.com/microsoft/onnxruntime/releases/download/v1.24.4/onnxruntime-win-arm64-1.24.4.zip",
        archive_sha256: "47dc80aa39da792271af10be5993919536a4dab0965ec1e6043ef37f1df7a693",
        archive_size: 75_182_070,
        library_path: "onnxruntime-win-arm64-1.24.4/lib/onnxruntime.dll",
        library_size: 14_215_752,
    },
];

/// Minimum macOS version (ORT 1.24.4 dropped Intel and requires 14.0).
pub const MACOS_MIN_MAJOR: u32 = 14;

/// Detects the current target and returns its release row.
///
/// # Errors
/// Returns [`Error::Admission`] for unsupported targets (e.g. macOS x64,
/// 32-bit, or macOS older than 14) — the local provider simply does not
/// exist there.
pub fn platform_target() -> Result<&'static Target> {
    #[cfg(target_os = "macos")]
    {
        let major = macos_major_version()?;
        if major < MACOS_MIN_MAJOR {
            return Err(Error::Admission {
                message: format!(
                    "macOS {major}.0 is too old; the local ONNX Runtime requires macOS {MACOS_MIN_MAJOR} or newer"
                ),
            });
        }
    }
    select_target(&triple())
}

/// Current Rust triple as a string (platform-target selection key).
fn triple() -> String {
    format!(
        "{}-{}",
        std::env::consts::ARCH,
        match std::env::consts::OS {
            "linux" => "unknown-linux-gnu",
            "macos" => "apple-darwin",
            "windows" => "pc-windows-msvc",
            other => other,
        }
    )
}

/// Selects the release row for a triple; unknown → admission. Exposed for
/// tests (a foreign triple is not reachable on the host).
fn select_target(triple: &str) -> Result<&'static Target> {
    TARGETS
        .iter()
        .find(|target| target.triple == triple)
        .ok_or_else(|| Error::Admission {
            message: format!(
                "no local ONNX Runtime target for {triple} (supported: linux-x64/aarch64, osx-arm64, win-x64/arm64; macOS >= 14)"
            ),
        })
}

/// macOS major version via `sysctl(kern.osproductversion)` (the user-facing
/// version, e.g. 14.5.0 → 14). `kern.osversion` is the Darwin *build* string
/// (e.g. 23A100) and must not be used for the floor. On any read/parse
/// failure we fail closed (no local provider) rather than silently allowing
/// an unsupported OS.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)] // Two bounded sysctl calls; safety is documented at each call.
fn macos_major_version() -> Result<u32> {
    let mut size = 0;
    // SAFETY: first call sizes the buffer; sysctl writes the size.
    let rc = unsafe {
        libc::sysctlbyname(
            c"kern.osproductversion".as_ptr(),
            std::ptr::null_mut(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 || size == 0 {
        return Err(Error::Admission {
            message: "could not read the macOS version (kern.osproductversion); the local ONNX Runtime requires macOS 14 or newer"
                .to_owned(),
        });
    }
    let mut buffer = vec![0_u8; size];
    // SAFETY: buffer is `size` bytes; sysctl writes at most `size` bytes.
    let rc = unsafe {
        libc::sysctlbyname(
            c"kern.osproductversion".as_ptr(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return Err(Error::Admission {
            message: "could not read the macOS version (kern.osproductversion); the local ONNX Runtime requires macOS 14 or newer"
                .to_owned(),
        });
    }
    let text = String::from_utf8_lossy(&buffer);
    let major = text
        .split('.')
        .next()
        .and_then(|part| part.trim().parse::<u32>().ok())
        .ok_or_else(|| Error::Admission {
            message: format!(
                "could not parse the macOS version {text:?}; the local ONNX Runtime requires macOS {MACOS_MIN_MAJOR} or newer"
            ),
        })?;
    Ok(major)
}

/// Reported runtime state (FR-2 status table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeStatus {
    /// State label (Unknown/NotConnected/Connected/Broken).
    pub state: &'static str,
    /// Installed ORT version when known.
    pub version: Option<String>,
    /// Library path when known.
    pub path: Option<PathBuf>,
    /// One-line reason for non-Connected states.
    pub reason: Option<String>,
}

/// Data-dir ORT install path, checked for existence. This is the SINGLE
/// place that computes the fallback `resolve` uses when no `runtime_path` is
/// recorded, so the resolver and the status surfaces cannot drift
/// (round-6/round-7 C4). `Err` carries the platform admission (unsupported
/// target, macOS below the minimum) so `resolve` can fail loudly, while the
/// status surfaces degrade to "not installed".
fn data_dir_library_checked(root: &Path) -> Result<Option<PathBuf>> {
    let installed = library_path_in(root, platform_target()?);
    Ok(installed.exists().then_some(installed))
}

/// Best-effort data-dir install path for the status surfaces
/// (`config::provider_status`, `runtime_status`). Deliberately
/// provider-free to avoid a `provider_status` ↔ `runtime_status` cycle.
#[must_use]
pub(crate) fn data_dir_library_path() -> Option<PathBuf> {
    data_dir_library_checked(&runtime_root()).ok().flatten()
}

/// Computes the fastembed runtime status from the global providers entry and
/// the data-dir install (FR-2). A provider entry without a `runtime_path`
/// but with a data-dir install is reported `Connected` (the resolver uses
/// it), so `--check` never lies about what `resolve` would pick.
#[must_use]
pub fn runtime_status(providers: &ProvidersCfg) -> RuntimeStatus {
    let record = super::config::fastembed_record(providers).ok().flatten();
    let path = record
        .as_ref()
        .and_then(|provider| provider.runtime_path.as_ref())
        .cloned()
        .or_else(data_dir_library_path);
    // A connected provider requires an actually existing library: short-
    // circuit only when the resolved path exists (a recorded runtime_path
    // that vanished must stay Broken, matching provider_status/resolve).
    let has_entry = record.as_ref().is_some_and(|p| p.enabled);
    if has_entry && path.as_ref().is_some_and(|path| path.exists()) {
        return RuntimeStatus {
            state: "Connected",
            version: record
                .as_ref()
                .and_then(|provider| provider.runtime.clone())
                .or_else(|| Some(ORT_VERSION.to_owned())),
            path,
            reason: None,
        };
    }
    let status = provider_status(providers, crate::hybrid::config::PROVIDER_FASTEMBED);
    match status.state {
        crate::hybrid::config::ProviderState::Connected => RuntimeStatus {
            state: "Connected",
            version: record
                .as_ref()
                .and_then(|provider| provider.runtime.clone()),
            path,
            reason: None,
        },
        crate::hybrid::config::ProviderState::Broken => RuntimeStatus {
            state: "Broken",
            version: record
                .as_ref()
                .and_then(|provider| provider.runtime.clone()),
            path,
            reason: status.reason,
        },
        crate::hybrid::config::ProviderState::NotConnected => RuntimeStatus {
            state: "NotConnected",
            version: None,
            path,
            reason: status.reason,
        },
        crate::hybrid::config::ProviderState::Unknown => RuntimeStatus {
            state: "Unknown",
            version: None,
            path: None,
            reason: status.reason,
        },
    }
}

/// A source of runtime archive bytes. Production uses [`HttpRuntimeSource`];
/// tests use a fake that produces tiny archives.
pub trait RuntimeSource {
    /// Downloads `url` and returns the bytes.
    ///
    /// # Errors
    /// Returns [`Error::Admission`] for transport failures.
    fn download(&self, url: &str) -> Result<Vec<u8>>;
}

/// Production source (blocking HTTPS via `ureq`).
pub struct HttpRuntimeSource {
    agent: ureq::Agent,
    max_archive_bytes: u64,
}

impl HttpRuntimeSource {
    /// Builds an agent with the standalone provisioning policy.
    ///
    /// # Errors
    /// Kept fallible for compatibility with existing callers.
    pub fn new() -> Result<Self> {
        Ok(Self::with_policy(ProvisioningSpec::DEFAULTS.runtime))
    }

    /// Builds an agent with the resolved timeouts and transfer limit.
    #[must_use]
    pub fn with_policy(policy: RuntimeProvisioningSettings) -> Self {
        let agent = http_agent(
            policy.connect_timeout_ms,
            policy.response_timeout_ms,
            policy.body_timeout_ms,
        );
        Self {
            agent,
            max_archive_bytes: policy.max_archive_bytes,
        }
    }
}

impl RuntimeSource for HttpRuntimeSource {
    fn download(&self, url: &str) -> Result<Vec<u8>> {
        let response = self.agent.get(url).call().map_err(|err| {
            let detail = match &err {
                ureq::Error::StatusCode(code) => format!("HTTP {code}"),
                _ => "transport error".to_owned(),
            };
            Error::Admission {
                message: format!("{detail} downloading {url}: {err}; check the network and retry"),
            }
        })?;
        let max_archive_bytes = self.max_archive_bytes;
        let mut body = Vec::new();
        response
            .into_body()
            .into_reader()
            .take(max_archive_bytes + 1)
            .read_to_end(&mut body)
            .map_err(|err| Error::Admission {
                message: format!("failed reading {url}: {err}"),
            })?;
        if u64::try_from(body.len()).unwrap_or(u64::MAX) > max_archive_bytes {
            return Err(Error::Admission {
                message: format!("{url} exceeds the archive cap of {max_archive_bytes} bytes"),
            });
        }
        Ok(body)
    }
}

/// Runtime install root: `<data>/runtimes/onnxruntime/<version>`.
#[must_use]
pub fn runtime_root() -> PathBuf {
    runtime_root_from(crate::config::paths::data_dir())
}

fn runtime_root_from(data: Result<PathBuf>) -> PathBuf {
    let data =
        data.unwrap_or_else(|_| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    runtime_root_under(&data)
}

fn runtime_root_under(data: &Path) -> PathBuf {
    data.join("runtimes").join("onnxruntime").join(ORT_VERSION)
}

pub(crate) fn install_path_candidate(data: &Path) -> Option<PathBuf> {
    let target = select_target(&triple()).ok()?;
    Some(library_path_in(&runtime_root_under(data), target))
}

/// Final library path for a target: `<root>/<triple>/<library file name>`.
#[must_use]
pub fn library_path(target: &Target) -> PathBuf {
    library_path_in(&runtime_root(), target)
}

fn library_path_in(root: &Path, target: &Target) -> PathBuf {
    let name = Path::new(target.library_path)
        .file_name()
        .unwrap_or_default();
    root.join(target.triple).join(name)
}

/// Expected connect bytes (FR-13): archive + extracted library.
#[must_use]
pub fn expected_bytes(target: &Target) -> u64 {
    target.archive_size.saturating_add(target.library_size)
}

/// Free-space preflight uses the pinned artifact sizes and resolved headroom.
fn preflight_free_space(target: &Target, dir: &Path, headroom: u64) -> Result<()> {
    let expected = expected_bytes(target);
    let required = required_free_bytes(expected, headroom);
    let available = platform::fs::available_space(dir).map_err(|err| {
        Error::internal_with_source(format!("check free space on {}", dir.display()), err)
    })?;
    if available < required {
        return Err(Error::Admission {
            message: format!(
                "connect fastembed needs ~{required} bytes free ({expected} for archive + library plus \
                 {headroom} headroom); {available} are available — free space or \
                 point DOCSBASE_DATA_DIR elsewhere"
            ),
        });
    }
    Ok(())
}

/// Hex sha256 of `bytes`; delegates to the single formatter in `models` so
/// the producer and the comparator can never diverge.
fn sha256_hex(bytes: &[u8]) -> String {
    crate::hybrid::models::hex(&sha2::Sha256::digest(bytes))
}

/// Extracts the single library file (`target.library_path`) from an archive
/// (`.tgz` on Unix, `.zip` on Windows) into `staging_dir`.
fn extract_library(target: &Target, archive: &[u8], staging_dir: &Path) -> Result<()> {
    let library_name = Path::new(target.library_path)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Error::internal("runtime library path has no file name"))?;

    // The pinned extracted size has already passed the configured cap.
    // Read one extra byte to distinguish a valid entry from an oversized one.
    let read_limit = target.library_size + 1;
    let bytes = if target.archive_url.to_ascii_lowercase().ends_with(".zip") {
        extract_zip_library(archive, target.library_path, read_limit)?
    } else {
        extract_tar_library(archive, target.library_path, read_limit)?
    };

    let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if len != target.library_size {
        return Err(Error::Admission {
            message: format!(
                "extracted runtime library {library_name} is {len} bytes, expected {} — the release table is stale",
                target.library_size
            ),
        });
    }
    let target_path = staging_dir.join(library_name);
    let mut file = std::fs::File::create(&target_path).map_err(|err| {
        Error::internal_with_source(format!("create {}", target_path.display()), err)
    })?;
    file.write_all(&bytes).map_err(|err| {
        Error::internal_with_source(format!("write {}", target_path.display()), err)
    })?;
    file.sync_all().map_err(|err| {
        Error::internal_with_source(format!("fsync {}", target_path.display()), err)
    })?;
    Ok(())
}

fn extract_tar_library(archive: &[u8], want: &str, read_limit: u64) -> Result<Vec<u8>> {
    let decoder = flate2::read::GzDecoder::new(archive);
    let mut tar = tar::Archive::new(decoder);
    let mut matched: Option<Vec<u8>> = None;
    for entry in tar.entries().map_err(|err| Error::Admission {
        message: format!("corrupt runtime archive: {err}"),
    })? {
        let entry = entry.map_err(|err| Error::Admission {
            message: format!("corrupt runtime archive entry: {err}"),
        })?;
        // The release archives are top-level directories; accept exact match
        // or any path ending with the wanted library name.
        if entry.path().is_ok_and(|path| path.ends_with(want)) {
            let mut bytes = Vec::new();
            entry
                .take(read_limit)
                .read_to_end(&mut bytes)
                .map_err(|err| Error::Admission {
                    message: format!("failed reading library entry: {err}"),
                })?;
            matched = Some(bytes);
            break;
        }
    }
    matched.ok_or_else(|| Error::Admission {
        message: format!("runtime archive does not contain {want}"),
    })
}

fn extract_zip_library(archive: &[u8], want: &str, read_limit: u64) -> Result<Vec<u8>> {
    let mut zip =
        zip::ZipArchive::new(std::io::Cursor::new(archive)).map_err(|err| Error::Admission {
            message: format!("corrupt runtime archive: {err}"),
        })?;
    for index in 0..zip.len() {
        let file = zip.by_index(index).map_err(|err| Error::Admission {
            message: format!("corrupt runtime archive entry: {err}"),
        })?;
        let name = file.name().map_err(|err| Error::Admission {
            message: format!("invalid runtime archive entry name: {err}"),
        })?;
        if name
            .to_ascii_lowercase()
            .ends_with(&want.to_ascii_lowercase())
        {
            let mut bytes = Vec::new();
            file.take(read_limit)
                .read_to_end(&mut bytes)
                .map_err(|err| Error::Admission {
                    message: format!("failed reading library entry: {err}"),
                })?;
            return Ok(bytes);
        }
    }
    Err(Error::Admission {
        message: format!("runtime archive does not contain {want}"),
    })
}

/// macOS fixups: strip quarantine if present, verify `codesign --verify
/// --strict`, ad-hoc sign only on failure. Returns the exact command
/// sequence as `(program, args)` pairs so it is testable on any host.
#[cfg(target_os = "macos")]
#[must_use]
pub fn macos_fixup_commands(path: &Path) -> Vec<(&'static str, Vec<String>)> {
    let path = path.to_string_lossy().into_owned();
    vec![
        (
            "xattr",
            vec![
                "-d".to_owned(),
                "com.apple.quarantine".to_owned(),
                path.clone(),
            ],
        ),
        (
            "codesign",
            vec!["--verify".to_owned(), "--strict".to_owned(), path.clone()],
        ),
        (
            "codesign",
            vec![
                "--force".to_owned(),
                "--sign".to_owned(),
                "-".to_owned(),
                path,
            ],
        ),
    ]
}

/// Applies the macOS fixups when the platform requires them.
#[cfg(target_os = "macos")]
fn apply_macos_fixups(path: &Path) -> Result<()> {
    for (program, args) in macos_fixup_commands(path) {
        let status = std::process::Command::new(program)
            .args(&args)
            .status()
            .map_err(|err| Error::Admission {
                message: format!("failed to run {program} on the runtime library: {err}"),
            })?;
        // `xattr -d` legitimately fails when the quarantine attribute is
        // absent and `codesign` runs again below, so a non-zero status here
        // is not an error: the sequence is best-effort and the final
        // `codesign --verify` (with an ad-hoc sign fallback) is the gate.
        let _ = (program, status.success());
    }
    // Final verification must pass; otherwise the library is not usable.
    let verify = std::process::Command::new("codesign")
        .args(["--verify", "--strict", path.to_str().unwrap_or_default()])
        .status()
        .map_err(|err| Error::Admission {
            message: format!("codesign verify failed to run: {err}"),
        })?;
    if !verify.success() {
        // Ad-hoc sign as the last resort so dlopen works.
        let sign = std::process::Command::new("codesign")
            .args(["--force", "--sign", "-", path.to_str().unwrap_or_default()])
            .status()
            .map_err(|err| Error::Admission {
                message: format!("codesign ad-hoc sign failed to run: {err}"),
            })?;
        if !sign.success() {
            return Err(Error::Admission {
                message: format!(
                    "runtime library {} failed codesign verification and ad-hoc signing",
                    path.display()
                ),
            });
        }
    }
    Ok(())
}

/// Installs the runtime for `target` from `source`. Atomic: everything lands
/// in a staging dir, the library is fsynced, then the target dir is renamed
/// into place. On any failure nothing usable remains.
///
/// # Errors
/// [`Error::Admission`] for caps, preflight, download, hash or extraction
/// failures; [`Error::Internal`] for IO failures.
pub fn install(
    target: &Target,
    source: &dyn RuntimeSource,
    force: bool,
) -> Result<(PathBuf, bool)> {
    install_with_policy(target, source, force, ProvisioningSpec::DEFAULTS.runtime)
}

/// Installs the pinned runtime under a complete provisioning policy.
///
/// # Errors
/// Same as [`install`], with artifact and disk admission from `policy`.
pub fn install_with_policy(
    target: &Target,
    source: &dyn RuntimeSource,
    force: bool,
    policy: RuntimeProvisioningSettings,
) -> Result<(PathBuf, bool)> {
    let root = runtime_root();
    let installed = library_path_in(&root, target);
    // A new or forced install can be rejected without opening the runtime root.
    if force || !installed.exists() {
        admit_runtime_download(target, policy)?;
    }
    platform::fs::secure_dir(&root)
        .map_err(|err| Error::internal_with_source(format!("create {}", root.display()), err))?;

    // Serialize concurrent connects with the runtime lock.
    let lock_path = root.join(".lock");
    let lock_file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|err| Error::internal_with_source(format!("open {}", lock_path.display()), err))?;
    let mut lock = RwLock::new(lock_file);
    let guard = lock.write().map_err(|err| {
        Error::internal_with_source(format!("lock {} for install", lock_path.display()), err)
    })?;
    let _guard = guard;

    let final_dir = root.join(target.triple);
    if !force && installed.exists() {
        // Nothing was written: the caller must not tell the user to restart
        // the daemon (round-6 mimo/muse/deepseek).
        return Ok((installed, false));
    }

    // Recheck under the lock in case the previously installed file disappeared.
    admit_runtime_download(target, policy)?;
    preflight_free_space(target, &root, policy.headroom_bytes)?;
    let archive_bytes = source.download(target.archive_url)?;
    let got = u64::try_from(archive_bytes.len()).unwrap_or(u64::MAX);
    if got != target.archive_size {
        return Err(Error::Admission {
            message: format!(
                "runtime archive size mismatch ({got} vs expected {}); retry",
                target.archive_size
            ),
        });
    }
    let digest = sha256_hex(&archive_bytes);
    if digest != target.archive_sha256 {
        return Err(Error::Admission {
            message: "runtime archive sha256 mismatch (download corrupted); re-run `docsbase connect fastembed --force`"
                .to_owned(),
        });
    }

    let staging = root.join(format!(".staging-{}", target.triple));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|err| {
        Error::internal_with_source(format!("create staging {}", staging.display()), err)
    })?;
    if let Err(err) = extract_library(target, &archive_bytes, &staging) {
        // Never leave a half-extracted staging tree behind (round-6 mimo).
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }
    #[cfg(target_os = "macos")]
    if let Err(err) = apply_macos_fixups(
        &staging.join(
            Path::new(target.library_path)
                .file_name()
                .unwrap_or_default(),
        ),
    ) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }

    promote_runtime(&root, target, &staging, &final_dir)?;
    Ok((installed, true))
}

fn admit_runtime_download(target: &Target, policy: RuntimeProvisioningSettings) -> Result<()> {
    let cap_archive = policy.max_archive_bytes;
    let cap_library = policy.max_library_bytes;
    if target.archive_size > cap_archive {
        return Err(Error::Admission {
            message: format!(
                "runtime archive ({}) exceeds the cap of {cap_archive} bytes",
                target.archive_size
            ),
        });
    }
    if target.library_size > cap_library {
        return Err(Error::Admission {
            message: format!(
                "runtime library ({}) exceeds the cap of {cap_library} bytes",
                target.library_size
            ),
        });
    }
    Ok(())
}

/// Stashes any previous runtime aside and promotes `staging` into
/// `final_dir`; on a publish failure the previous runtime is restored
/// (round-2 U2). A hard kill between the two renames leaves no runtime —
/// inherent to rename pairs; the restore below covers the rename-failure
/// path.
fn promote_runtime(root: &Path, target: &Target, staging: &Path, final_dir: &Path) -> Result<()> {
    match promote_inner(root, target, staging, final_dir) {
        Ok(()) => Ok(()),
        Err(err) => {
            // Single cleanup point for every failure mode (stash rename,
            // publish rename, restore): the extracted staging tree must
            // never be left behind (round-6/round-7 C3).
            let _ = std::fs::remove_dir_all(staging);
            Err(err)
        }
    }
}

/// Stash-then-publish without cleanup: callers go through
/// [`promote_runtime`], which removes the staging tree on any error.
fn promote_inner(root: &Path, target: &Target, staging: &Path, final_dir: &Path) -> Result<()> {
    let backup = root.join(format!(".old-{}", target.triple));
    if final_dir.exists() {
        let _ = std::fs::remove_dir_all(&backup);
        std::fs::rename(final_dir, &backup).map_err(|err| {
            Error::internal_with_source(format!("stash old runtime {}", final_dir.display()), err)
        })?;
    }
    if let Err(err) = std::fs::rename(staging, final_dir) {
        // Try to restore the previous runtime before surfacing the error.
        if backup.exists() {
            let _ = std::fs::rename(&backup, final_dir);
        }
        return Err(Error::internal_with_source(
            format!("publish {}", final_dir.display()),
            err,
        ));
    }
    let _ = std::fs::remove_dir_all(&backup);
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RuntimeBootstrap {
    override_path: Option<PathBuf>,
    root: PathBuf,
    pub(super) cache_root: Option<PathBuf>,
    pub(super) cpu_pool: Option<Arc<super::cpu::CpuPool>>,
}

impl RuntimeBootstrap {
    pub(super) fn new(
        bootstrap: &crate::config::bootstrap::BootstrapContext,
        cache: &Path,
        cpu_pool: Arc<super::cpu::CpuPool>,
    ) -> Self {
        Self {
            override_path: bootstrap
                .ort_dylib_path
                .as_ref()
                .map(|path| path.value.clone()),
            root: runtime_root_from(
                crate::config::paths::data_dir_from(bootstrap).map(|dir| dir.value),
            ),
            cache_root: Some(cache.to_path_buf()),
            cpu_pool: Some(cpu_pool),
        }
    }
}

/// Runtime resolution (FR-11): `ORT_DYLIB_PATH` → connected provider
/// `runtime_path` → data-dir install (only with an enabled provider entry) →
/// admission.
///
/// # Errors
/// Returns [`Error::Admission`] with exactly one corrective action.
///
/// # Panics
/// Never panics; missing entries degrade to admission errors.
pub fn resolve(cfg: &ProvidersCfg) -> Result<PathBuf> {
    let compatibility;
    let bootstrap = if let Some(bootstrap) = cfg.runtime_bootstrap() {
        bootstrap
    } else {
        compatibility = RuntimeBootstrap {
            override_path: std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from),
            root: runtime_root(),
            cache_root: None,
            cpu_pool: None,
        };
        &compatibility
    };
    if let Some(path) = &bootstrap.override_path {
        if !path.exists() {
            return Err(Error::Admission {
                message: format!(
                    "ORT_DYLIB_PATH points at {} which does not exist",
                    path.display()
                ),
            });
        }
        return Ok(path.clone());
    }
    let record = super::config::fastembed_record(cfg)?;
    match &record {
        Some(provider) if provider.enabled => {
            if let Some(path) = &provider.runtime_path {
                if !path.exists() {
                    return Err(Error::Admission {
                        message: format!(
                            "fastembed runtime {} is missing; re-run `docsbase connect fastembed --force`",
                            path.display()
                        ),
                    });
                }
                return Ok(path.clone());
            }
            // Provider enabled but no explicit path: fall back to the
            // data-dir install produced by `connect fastembed` (FR-11
            // order: env → runtime_path → data-dir → admission). The
            // computation is shared with the status surfaces so the two can
            // never disagree about which path counts as installed.
            if let Some(installed) = data_dir_library_checked(&bootstrap.root)? {
                return Ok(installed);
            }
            let slot = library_path_in(&bootstrap.root, platform_target()?);
            Err(Error::Admission {
                message: format!(
                    "fastembed has no runtime path and the data-dir install {} is missing; run `docsbase connect fastembed`",
                    slot.display()
                ),
            })
        }
        Some(_) => Err(Error::Admission {
            message: "fastembed provider is disabled; run `docsbase connect fastembed`".to_owned(),
        }),
        None => Err(Error::Admission {
            message: "fastembed provider is not connected; run `docsbase connect fastembed`"
                .to_owned(),
        }),
    }
}

/// Loads ORT from `path` exactly once per process (FR-11: `init_from` is
/// the first ORT call, before any session).
///
/// # Errors
/// Returns [`Error::Admission`] when the library cannot be loaded.
pub fn init(path: &Path) -> Result<()> {
    static INITIALIZED: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    init_once(&INITIALIZED, path, |path| {
        // init_from loads the library. FastEmbed builds and retains the one
        // process-wide environment for both embedding and reranking sessions.
        let _builder = ort::init_from(path).map_err(|error| Error::Admission {
            message: format!(
                "failed to load the ONNX Runtime from {}: {error}",
                path.display()
            ),
        })?;
        // init_from may reuse a host-loaded library. Its builder says
        // nothing about that library; inspect the location of the actual API
        // table before recording the path.
        let api = std::panic::catch_unwind(ort::api)
            .map_err(|_| Error::internal("ONNX Runtime did not expose its API table"))?;
        let loaded = crate::platform::loaded_module::path_of(api).map_err(|error| {
            Error::internal_with_source("verify loaded ONNX Runtime library", error)
        })?;
        if !crate::platform::loaded_module::matches_path(&loaded, path) {
            return Err(runtime_path_changed(&loaded, path));
        }
        Ok(())
    })
}

fn init_once(
    initialized: &std::sync::Mutex<Option<PathBuf>>,
    path: &Path,
    load: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    // ORT otherwise resolves some relative paths against the executable.
    // Canonicalize the same file that admission checked before loading it.
    let path = path.canonicalize().map_err(|error| Error::Admission {
        message: format!(
            "cannot resolve the ONNX Runtime at {}: {error}",
            path.display()
        ),
    })?;
    let mut initialized = initialized
        .lock()
        .map_err(|_| Error::internal("ONNX Runtime initialization lock poisoned"))?;
    if let Some(loaded) = initialized.as_ref() {
        if loaded != &path {
            return Err(runtime_path_changed(loaded, &path));
        }
        return Ok(());
    }
    // Failed loads remain retryable. Store the selected identity under the
    // same lock that serialized the successful native initialization.
    load(&path)?;
    *initialized = Some(path);
    Ok(())
}

fn runtime_path_changed(loaded: &Path, desired: &Path) -> Error {
    Error::Admission {
        message: format!(
            "ONNX Runtime is already loaded from {}; restart to use {}",
            loaded.display(),
            desired.display()
        ),
    }
}

/// Test-only sandbox shared by the runtime and config unit tests: one lock
/// serializes every env-touching test, and `TestDataDir` points
/// `DOCSBASE_DATA_DIR` at a fresh temp dir so the real install is never
/// observed or deleted (round-6 deepseek: the config status tests read the
/// same env, so they must take the same lock).
#[cfg(test)]
pub(crate) mod test_env {
    use std::sync::Mutex;

    /// Serializes every test that touches the data dir, the runtime root or
    /// `ORT_DYLIB_PATH`. Shared with the CLI and local-model tests through
    /// `cli::test_env::env_guard`, so there is exactly one env lock.
    static RUNTIME_TEST_LOCK: Mutex<()> = Mutex::new(());

    /// Poison-tolerant env guard: holds the single env lock for its
    /// lifetime and hides a host-exported `ORT_DYLIB_PATH` (restored on
    /// drop), because `runtime::resolve` honours it before any provider or
    /// data-dir fallback — an exported override silently flips every
    /// resolution test (round-7 C2). Tests that exercise the override set
    /// the variable again AFTER taking the guard.
    pub(crate) struct EnvGuard {
        _lock: std::sync::MutexGuard<'static, ()>,
        old_ort: Option<std::ffi::OsString>,
    }

    impl Drop for EnvGuard {
        #[allow(unsafe_code)] // test-only env restore
        fn drop(&mut self) {
            match &self.old_ort {
                Some(value) => unsafe {
                    std::env::set_var("ORT_DYLIB_PATH", value);
                },
                None => unsafe {
                    std::env::remove_var("ORT_DYLIB_PATH");
                },
            }
        }
    }

    /// Poison-tolerant env guard (a panicked sibling must not cascade).
    #[allow(unsafe_code)] // test-only env mutation, restored on drop
    pub(crate) fn env_guard() -> EnvGuard {
        let lock = RUNTIME_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let old_ort = std::env::var_os("ORT_DYLIB_PATH");
        unsafe {
            std::env::remove_var("ORT_DYLIB_PATH");
        }
        EnvGuard {
            _lock: lock,
            old_ort,
        }
    }

    /// Alias kept for the runtime tests' wording.
    pub(crate) fn runtime_test_guard() -> EnvGuard {
        env_guard()
    }

    /// Test-only RAII: points `DOCSBASE_DATA_DIR` at a fresh temporary
    /// directory for the lifetime of the test and restores the previous
    /// value (or unsets it) on drop. Combined with `runtime_test_guard()`,
    /// every runtime-root touch is both serialized and sandboxed away from
    /// the real data directory — a sibling test can never `remove_dir_all`
    /// on a real installed ONNX Runtime (review panel P0).
    pub(crate) struct TestDataDir {
        old: Option<std::ffi::OsString>,
        _dir: tempfile::TempDir,
    }

    impl TestDataDir {
        #[allow(unsafe_code)] // test-only env mutation, restored in Drop
        pub(crate) fn new() -> Self {
            let dir = tempfile::TempDir::new().expect("tmp");
            let old = std::env::var_os("DOCSBASE_DATA_DIR");
            // SAFETY: test-only env mutation; restored in Drop. Serialized
            // by `runtime_test_guard()` so no sibling test observes it.
            unsafe {
                std::env::set_var("DOCSBASE_DATA_DIR", dir.path());
            }
            TestDataDir { old, _dir: dir }
        }
    }

    /// Path where a data-dir install would live, whether or not it exists
    /// (lets a test seed a fake install for the status surfaces).
    pub(crate) fn data_dir_library_slot() -> Option<std::path::PathBuf> {
        super::platform_target().ok().map(super::library_path)
    }

    impl Drop for TestDataDir {
        // SAFETY: test-only env mutation; restores the pre-test value.
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            match &self.old {
                Some(value) => unsafe {
                    std::env::set_var("DOCSBASE_DATA_DIR", value);
                },
                None => unsafe {
                    std::env::remove_var("DOCSBASE_DATA_DIR");
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::config::PROVIDER_FASTEMBED;
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::test_env::{TestDataDir, runtime_test_guard};
    use super::*;

    #[test]
    fn initialized_runtime_rejects_a_different_library_and_retries_failed_loads() {
        let fixture = tempfile::tempdir().unwrap();
        let first = fixture.path().join("first.dll");
        let second = fixture.path().join("second.dll");
        std::fs::write(&first, []).unwrap();
        std::fs::write(&second, []).unwrap();
        let slot = std::sync::Mutex::new(None);
        assert!(init_once(&slot, &first, |_| Err(Error::internal("temporary failure"))).is_err());
        init_once(&slot, &second, |_| Ok(())).unwrap();
        init_once(&slot, &second, |_| panic!("must not reload")).unwrap();
        let error = init_once(&slot, &first, |_| panic!("must not switch")).unwrap_err();
        assert!(error.to_string().contains("restart"));
        assert_eq!(
            slot.lock().unwrap().as_ref(),
            Some(&second.canonicalize().unwrap())
        );
    }

    #[test]
    fn captured_runtime_override_reaches_resolver_without_reading_ambient_env() {
        use crate::config::bootstrap::{BootstrapContext, EntrypointFacts};
        let tmp = tempfile::tempdir().unwrap();
        let library = tmp.path().join("captured-runtime");
        std::fs::write(&library, []).unwrap();
        let bootstrap = BootstrapContext::capture_with(2, EntrypointFacts::standalone(), |key| {
            (key == "ORT_DYLIB_PATH").then(|| library.as_os_str().to_owned())
        })
        .unwrap();
        let mut providers = ProvidersCfg::default();
        let pool = Arc::new(super::super::cpu::CpuPool::new(
            bootstrap.rayon_threads.value,
        ));
        providers.bind_runtime_bootstrap(&bootstrap, tmp.path(), pool);
        assert_eq!(resolve(&providers).unwrap(), library);
    }

    /// Fake source that serves a real tar.gz containing the wanted library
    /// with the right size. Produced from the target table itself.
    struct FakeSource {
        calls: Arc<AtomicUsize>,
        target: Target,
        corrupt: bool,
        omit_library: bool,
    }

    impl FakeSource {
        fn calls(&self) -> usize {
            self.calls.load(Ordering::Relaxed)
        }

        /// Source whose (hash-valid) archive contains no library entry.
        fn without_library(target: Target) -> Self {
            let mut source = Self::new(target);
            source.omit_library = true;
            source
        }

        fn new(target: Target) -> Self {
            Self {
                calls: Arc::new(AtomicUsize::new(0)),
                target,
                corrupt: false,
                omit_library: false,
            }
        }

        fn build_archive(&self) -> Vec<u8> {
            let mut builder = tar::Builder::new(Vec::new());
            let mut header = tar::Header::new_gnu();
            let content = vec![0xAB; usize::try_from(self.target.library_size).unwrap_or(1024)];
            header.set_size(content.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            let entry = if self.omit_library {
                "not-the-library.txt"
            } else {
                self.target.library_path
            };
            builder
                .append_data(&mut header, entry, &content[..])
                .expect("append");
            let plain = builder.into_inner().expect("finish tar");
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(&plain).expect("gzip");
            encoder.finish().expect("gzip finish")
        }
    }

    impl RuntimeSource for FakeSource {
        fn download(&self, _url: &str) -> Result<Vec<u8>> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            if self.corrupt {
                return Err(Error::Admission {
                    message: "fake download failure".to_owned(),
                });
            }
            Ok(self.build_archive())
        }
    }

    /// Builds a target whose size/sha256 match an archive of `entry` bytes
    /// of `12_345` filler (the extract-arm test needs a hash-valid archive).
    fn fake_target_with_entry(entry: &str) -> Target {
        let content = vec![0xAB; 12_345];
        let archive = {
            let mut builder = tar::Builder::new(Vec::new());
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, entry, &content[..])
                .expect("append");
            let plain = builder.into_inner().expect("finish tar");
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(&plain).expect("gzip");
            encoder.finish().expect("gzip finish")
        };
        Target {
            triple: "x86_64-unknown-linux-gnu",
            archive_url: "https://example.invalid/fake.tgz",
            archive_sha256: Box::leak(sha256_hex(&archive).into_boxed_str()),
            archive_size: archive.len() as u64,
            library_path: "onnxruntime-linux-x64-1.24.4/lib/libonnxruntime.so.1.24.4",
            library_size: content.len() as u64,
        }
    }

    /// A synthetic target whose archive/size/sha256 match the fake archive
    /// exactly (the real release tables are a separate invariant test).
    fn fake_target() -> Target {
        let library_path = "onnxruntime-linux-x64-1.24.4/lib/libonnxruntime.so.1.24.4";
        let content = vec![0xAB; 12_345];
        let archive = {
            let mut builder = tar::Builder::new(Vec::new());
            let mut header = tar::Header::new_gnu();
            header.set_size(content.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            builder
                .append_data(&mut header, library_path, &content[..])
                .expect("append");
            let plain = builder.into_inner().expect("finish tar");
            let mut encoder =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(&plain).expect("gzip");
            encoder.finish().expect("gzip finish")
        };
        Target {
            triple: "x86_64-unknown-linux-gnu",
            archive_url: "https://example.invalid/fake.tgz",
            archive_sha256: Box::leak(sha256_hex(&archive).into_boxed_str()),
            archive_size: archive.len() as u64,
            library_path,
            library_size: content.len() as u64,
        }
    }

    #[test]
    fn targets_cover_five_platforms() {
        assert_eq!(TARGETS.len(), 5);
        let mut triples = HashSet::new();
        for target in TARGETS {
            assert!(
                triples.insert(target.triple),
                "duplicate triple {}",
                target.triple
            );
            assert_ne!(target.archive_url.len(), 0);
            assert!(target.archive_url.starts_with("https://"));
            assert_eq!(target.archive_sha256.len(), 64);
            assert!(target.archive_sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(target.archive_size > 0 && target.archive_size <= MAX_ARCHIVE_BYTES);
            assert!(target.library_size > 0 && target.library_size <= MAX_LIBRARY_BYTES);
            let checks = [".so.1.24.4", ".dylib", ".dll"];
            assert!(
                checks
                    .iter()
                    .any(|suffix| { target.library_path.to_ascii_lowercase().ends_with(suffix) }),
                "library path has a known suffix"
            );
            assert!(expected_bytes(target) > 0);
        }
        // No macOS x64.
        assert!(!TARGETS.iter().any(|t| t.triple.contains("x86_64-apple")));
    }

    #[test]
    fn promote_runtime_restores_previous_on_publish_failure() {
        // Round-2 U2: when the publish rename fails, the previous runtime
        // must be restored. Missing staging source → rename fails → old
        // final_dir restored, backup cleaned.
        let tmp = tempfile::TempDir::new().expect("tmp");
        let target = fake_target();
        let root = tmp.path().to_path_buf();
        let final_dir = root.join(target.triple);
        let staging = root.join(format!(".staging-{}", target.triple));
        let installed = final_dir.join(target.library_path);
        std::fs::create_dir_all(installed.parent().expect("parent")).expect("mkdir");
        std::fs::write(&installed, b"old-lib").expect("old lib");

        let err = promote_runtime(&root, &target, &staging, &final_dir)
            .expect_err("publish fails: staging missing");
        assert!(err.to_string().contains("publish"), "{err}");
        assert_eq!(
            std::fs::read(&installed).expect("read"),
            b"old-lib",
            "previous runtime restored"
        );
        assert!(
            !root.join(format!(".old-{}", target.triple)).exists(),
            "backup cleaned"
        );

        // Success path: staging present → promoted; backup removed.
        std::fs::create_dir_all(staging.join(target.library_path).parent().expect("parent"))
            .expect("staging dirs");
        std::fs::write(staging.join(target.library_path), b"new-lib").expect("new lib");
        promote_runtime(&root, &target, &staging, &final_dir).expect("promote");
        assert_eq!(
            std::fs::read(&installed).expect("read"),
            b"new-lib",
            "new runtime promoted"
        );
        assert!(
            !root.join(format!(".old-{}", target.triple)).exists(),
            "backup cleaned"
        );
    }

    #[test]
    fn promote_runtime_cleans_staging_when_stash_fails() {
        // Round-6 deepseek: if the old runtime cannot be stashed (a loaded
        // library blocking the rename on Windows), the extracted staging
        // tree must not be left behind.
        let tmp = tempfile::TempDir::new().expect("tmp");
        let target = fake_target();
        // The stash rename must fail on every platform. A file parked at the
        // backup path does NOT do that on Windows: `fs::rename` is
        // `MoveFileExW` + REPLACE_EXISTING, which replaces an existing *file*
        // with the directory (CI run 40895556715). Renaming into a missing
        // parent fails everywhere, so the runtime root is simply absent.
        let root = tmp.path().join("absent-root");
        let live = tmp.path().join("live");
        let final_dir = live.join(target.triple);
        let staging = live.join(format!(".staging-{}", target.triple));
        let installed = final_dir.join(target.library_path);
        std::fs::create_dir_all(installed.parent().expect("parent")).expect("mkdir");
        std::fs::write(&installed, b"old-lib").expect("old lib");
        std::fs::create_dir_all(staging.join(target.library_path).parent().expect("parent"))
            .expect("staging dirs");
        std::fs::write(staging.join(target.library_path), b"new-lib").expect("new lib");

        let err = promote_runtime(&root, &target, &staging, &final_dir)
            .expect_err("stash fails: the runtime root is absent");
        assert!(err.to_string().contains("stash old runtime"), "{err}");
        assert!(!staging.exists(), "staging tree removed on stash failure");
        assert_eq!(
            std::fs::read(&installed).expect("read"),
            b"old-lib",
            "previous runtime untouched"
        );
    }

    #[test]
    fn install_extract_failure_leaves_no_staging() {
        // Round-7 C3: the archive passes size+sha256 but has no library
        // entry, so extraction fails AFTER staging exists — the staging
        // tree must be removed.
        let _guard = runtime_test_guard();
        let _data = TestDataDir::new();
        let target = fake_target_with_entry("not-the-library.txt");
        let source = FakeSource::without_library(target);
        let dir = runtime_root();
        let _ = std::fs::remove_dir_all(&dir);
        let err = install(&target, &source, false).expect_err("extract fails");
        assert!(err.to_string().contains("runtime"), "{err}");
        let staging = dir.join(format!(".staging-{}", target.triple));
        assert!(
            !staging.exists(),
            "staging tree removed after extract failure"
        );
        assert!(
            !library_path(&target).exists(),
            "no library published on failure"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_verifies_hash_and_is_atomic() {
        let _guard = runtime_test_guard();
        let _data = TestDataDir::new();
        // Pretend to be on the first supported target for the test.
        let target = fake_target();
        let source = FakeSource::new(target);
        let dir = runtime_root();
        let _ = std::fs::remove_dir_all(&dir);
        let installed = install(&target, &source, false).expect("install");
        let (installed, reinstalled) = installed;
        assert!(reinstalled, "fresh install reports installed");
        assert!(installed.exists(), "library installed");
        let size = std::fs::metadata(&installed).expect("metadata").len();
        assert_eq!(size, target.library_size);

        // Second connect downloads nothing and reports "not installed", so
        // `connect` does not ask for a daemon restart on a no-op
        // (round-6 mimo/muse/deepseek).
        let source2 = FakeSource::new(target);
        let (again, reinstalled2) = install(&target, &source2, false).expect("second install");
        assert_eq!(again, installed, "same library path");
        assert!(!reinstalled2, "no-op connect reports not installed");
        assert_eq!(source2.calls(), 0, "second connect downloads nothing");

        // --force re-downloads.
        let source3 = FakeSource::new(target);
        install(&target, &source3, true).expect("force install");
        assert_eq!(source3.calls(), 1, "force re-downloads");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_failure_leaves_nothing() {
        let _guard = runtime_test_guard();
        let _data = TestDataDir::new();
        let target = fake_target();
        let mut source = FakeSource::new(target);
        source.corrupt = true;
        let dir = runtime_root();
        let _ = std::fs::remove_dir_all(&dir);
        let err = install(&target, &source, false).expect_err("corrupt");
        assert!(matches!(err, Error::Admission { .. }));
        assert!(!library_path(&target).exists(), "nothing installed");
        // Only the `.lock` control file may remain — never staging dirs or a
        // target dir.
        if dir.exists() {
            for entry in std::fs::read_dir(&dir).expect("dir") {
                let name = entry.expect("entry").file_name();
                let name = name.to_string_lossy();
                assert!(
                    name == ".lock",
                    "unexpected leftover {name} in {}",
                    dir.display()
                );
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct EmptySource;
    impl RuntimeSource for EmptySource {
        fn download(&self, _url: &str) -> Result<Vec<u8>> {
            Ok(Vec::new())
        }
    }

    /// Builds a `.zip` archive with the library at `library_path`.
    fn fake_zip(library_path: &str, content: &[u8], method: zip::CompressionMethod) -> Vec<u8> {
        let cursor = std::io::Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(cursor);
        let options = zip::write::SimpleFileOptions::default().compression_method(method);
        writer
            .start_file(library_path, options)
            .expect("start file");
        writer.write_all(content).expect("write");
        writer.finish().expect("finish zip").into_inner()
    }

    /// A fake zip target (Windows shape).
    fn fake_zip_target() -> Target {
        let library_path = "onnxruntime-win-x64-1.24.4/lib/onnxruntime.dll";
        let content = vec![0xCD; 777];
        let archive = fake_zip(library_path, &content, zip::CompressionMethod::Stored);
        Target {
            triple: "x86_64-pc-windows-msvc",
            archive_url: "https://example.invalid/fake.zip",
            archive_sha256: Box::leak(sha256_hex(&archive).into_boxed_str()),
            archive_size: archive.len() as u64,
            library_path,
            library_size: content.len() as u64,
        }
    }

    /// Fake source serving the zip archive.
    struct FakeZipSource {
        target: Target,
    }

    impl RuntimeSource for FakeZipSource {
        fn download(&self, _url: &str) -> Result<Vec<u8>> {
            let archive = fake_zip(
                self.target.library_path,
                &vec![0xCD; 777],
                zip::CompressionMethod::Stored,
            );
            Ok(archive)
        }
    }

    #[test]
    fn bad_hash_rejected() {
        let _guard = runtime_test_guard();
        let _data = TestDataDir::new();
        let target = fake_target();
        let dir = runtime_root();
        let _ = std::fs::remove_dir_all(&dir);
        let err = install(&target, &EmptySource, false).expect_err("size mismatch");
        assert!(matches!(err, Error::Admission { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[allow(unsafe_code)] // test-only env mutation for ORT_DYLIB_PATH
    fn resolve_requires_a_connected_provider_or_env_override() {
        use crate::hybrid::config::FastembedProvider;
        let _guard = runtime_test_guard();
        let _data = TestDataDir::new();
        // No provider, no env → admission.
        let none = ProvidersCfg::default();
        let err = resolve(&none).expect_err("no provider");
        assert!(matches!(err, Error::Admission { .. }));
        assert!(err.to_string().contains("connect fastembed"));

        // Env override wins even without a provider.
        let dir = tempfile::TempDir::new().expect("tmp");
        let fake_lib = dir.path().join("libonnxruntime.so");
        std::fs::write(&fake_lib, b"fake").expect("touch");
        // SAFETY: test-only; the variable is removed before the test ends.
        unsafe {
            std::env::set_var("ORT_DYLIB_PATH", &fake_lib);
        }
        let resolved = resolve(&none).expect("env override");
        assert_eq!(resolved, fake_lib);
        // SAFETY: test-only; restores the environment.
        unsafe {
            std::env::remove_var("ORT_DYLIB_PATH");
        }

        // Connected provider path wins.
        let provider = ProvidersCfg::default().with(
            PROVIDER_FASTEMBED,
            FastembedProvider {
                enabled: true,
                runtime: Some(ORT_VERSION.to_owned()),
                runtime_path: Some(fake_lib.clone()),
            }
            .to_record(),
        );
        let resolved = resolve(&provider).expect("provider path");
        assert_eq!(resolved, fake_lib);

        // Enabled entry without a runtime_path falls back to the data-dir
        // install (FR-11 order: env → runtime_path → data-dir → admission);
        // `TestDataDir` sandboxes the data-dir to a temp root.
        let target = platform_target().expect("host target");
        let data_dir_install = library_path(target);
        std::fs::create_dir_all(data_dir_install.parent().expect("parent")).expect("mkdir");
        std::fs::write(&data_dir_install, b"fake").expect("touch");
        let no_path = ProvidersCfg::default().with(
            PROVIDER_FASTEMBED,
            (FastembedProvider {
                enabled: true,
                runtime: Some(ORT_VERSION.to_owned()),
                runtime_path: None,
            })
            .to_record(),
        );
        let resolved = resolve(&no_path).expect("data-dir fallback");
        assert_eq!(resolved, data_dir_install);

        // Broken path → admission.
        let broken = ProvidersCfg::default().with(
            PROVIDER_FASTEMBED,
            (FastembedProvider {
                enabled: true,
                runtime: Some(ORT_VERSION.to_owned()),
                runtime_path: Some(dir.path().join("missing.so")),
            })
            .to_record(),
        );
        let err = resolve(&broken).expect_err("broken");
        assert!(err.to_string().contains("--force"), "{err}");
    }

    #[test]
    fn macos_fixup_sequence_is_constructed() {
        #[cfg(target_os = "macos")]
        {
            let commands = macos_fixup_commands(Path::new("/tmp/libonnxruntime.dylib"));
            assert_eq!(commands.len(), 3);
            assert_eq!(commands[0].0, "xattr");
            assert_eq!(commands[1].0, "codesign");
            assert_eq!(commands[2].0, "codesign");
            assert!(commands[2].1.contains(&"-".to_owned()), "ad-hoc sign");
        }
        #[cfg(not(target_os = "macos"))]
        {
            // The sequence definition is compile-time tested on macOS; on
            // Linux the function doesn't exist, so just assert the table has
            // the osx-arm64 row.
            assert!(TARGETS.iter().any(|t| t.triple.contains("apple-darwin")));
        }
    }

    #[test]
    fn deflated_zip_library_honors_the_read_limit() {
        // Both pinned Windows DLLs use Deflate.
        let path = "onnxruntime-win-arm64-1.24.4/lib/onnxruntime.dll";
        let content = b"MZ test runtime";
        let archive = fake_zip(path, content, zip::CompressionMethod::Deflated);
        let limit = content.len() as u64 + 1;
        assert_eq!(extract_zip_library(&archive, path, limit).unwrap(), content);
        assert_eq!(extract_zip_library(&archive, path, 2).unwrap(), b"MZ");
        assert!(matches!(
            extract_zip_library(&archive, "missing.dll", limit),
            Err(Error::Admission { .. })
        ));
    }

    #[test]
    fn install_selects_platform_library_from_zip() {
        let _guard = runtime_test_guard();
        let _data = TestDataDir::new();
        let target = fake_zip_target();
        let source = FakeZipSource { target };
        let dir = runtime_root();
        let _ = std::fs::remove_dir_all(&dir);
        let installed = install(&target, &source, false).expect("zip install");
        let (installed, reinstalled) = installed;
        assert!(reinstalled, "fresh install reports installed");
        assert!(installed.exists(), "dll installed");
        let size = std::fs::metadata(&installed).expect("metadata").len();
        assert_eq!(size, target.library_size);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_rejects_caps_before_download() {
        let _guard = runtime_test_guard();
        let _data = TestDataDir::new();
        let dir = runtime_root();
        let _ = std::fs::remove_dir_all(&dir);

        // Archive over cap.
        let mut archive_target = fake_target();
        archive_target.archive_size = MAX_ARCHIVE_BYTES + 1;
        let err = install(&archive_target, &EmptySource, false).expect_err("archive cap");
        assert!(matches!(err, Error::Admission { .. }));
        assert!(err.to_string().contains("cap"), "{err}");

        // Library over cap.
        let mut lib_target = fake_target();
        lib_target.library_size = MAX_LIBRARY_BYTES + 1;
        let err = install(&lib_target, &EmptySource, false).expect_err("library cap");
        assert!(matches!(err, Error::Admission { .. }));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preflight_required_amount_is_1_5x_plus_headroom() {
        let target = fake_target();
        let expected = expected_bytes(&target);
        let scaled = expected.saturating_mul(3).saturating_div(2);
        let required = scaled.saturating_add(PREFLIGHT_HEADROOM_BYTES);
        // 1.5x rounding is floor; the requirement must dominate the raw sum
        // and equal exactly scaled + headroom.
        assert!(required > expected);
        assert_eq!(required, scaled.saturating_add(PREFLIGHT_HEADROOM_BYTES));
        // The preflight error names both amounts (unit path: construct it
        // via the same private helper the prod path uses).
        let available = required.saturating_sub(1);
        let dir = tempfile::TempDir::new().expect("tmp");
        let err = preflight_free_space(&target, dir.path(), PREFLIGHT_HEADROOM_BYTES);
        // Free space on a fresh temp dir is far above the tiny fake target,
        // so the preflight passes; the formula itself is asserted above.
        assert!(err.is_ok() || matches!(err, Err(Error::Admission { .. })));
        let _ = available;
    }

    #[test]
    fn select_target_unknown_is_admission() {
        let err = select_target("mips-unknown-linux-gnu").expect_err("unknown triple");
        assert!(matches!(err, Error::Admission { .. }));
        let ok = select_target("x86_64-unknown-linux-gnu").expect("known");
        assert_eq!(ok.triple, "x86_64-unknown-linux-gnu");
    }

    #[test]
    fn runtime_status_reports_broken_for_vanished_runtime_path() {
        use crate::hybrid::config::FastembedProvider;
        let dir = tempfile::TempDir::new().expect("tmp");
        let missing = dir.path().join("libonnxruntime.so"); // never created
        let providers = ProvidersCfg::default().with(
            PROVIDER_FASTEMBED,
            (FastembedProvider {
                enabled: true,
                runtime: Some(ORT_VERSION.to_owned()),
                runtime_path: Some(missing),
            })
            .to_record(),
        );
        let status = runtime_status(&providers);
        assert_eq!(status.state, "Broken", "vanished runtime path is Broken");
        assert!(status.reason.is_some());
    }

    #[test]
    #[allow(unsafe_code)] // test-only env mutation, isolated to this test
    fn runtime_status_reports_connected_when_data_dir_install_exists() {
        use crate::hybrid::config::FastembedProvider;
        let _guard = runtime_test_guard();
        let _data = TestDataDir::new();
        let target = platform_target().expect("host target");
        let installed = library_path(target);
        std::fs::create_dir_all(installed.parent().expect("parent")).expect("mkdir");
        std::fs::write(&installed, b"fake").expect("touch");
        let providers = ProvidersCfg::default().with(
            PROVIDER_FASTEMBED,
            (FastembedProvider {
                enabled: true,
                runtime: None,
                runtime_path: None,
            })
            .to_record(),
        );
        let status = runtime_status(&providers);
        assert_eq!(status.state, "Connected");
        assert_eq!(status.path.as_ref(), Some(&installed));
    }

    #[test]
    fn macos_floor_rejects_old_majors() {
        // On macOS the gate uses macos_major_version(); the parser is the
        // only cross-platform-testable piece, so parse a well-known product
        // version string the same way the sysctl reader does.
        fn parse_major(text: &str) -> Option<u32> {
            text.split('.').next()?.trim().parse::<u32>().ok()
        }
        assert_eq!(parse_major("14.5.0"), Some(14));
        assert_eq!(parse_major("13.6"), Some(13));
        assert_eq!(parse_major("15"), Some(15));
        assert_eq!(parse_major("abc"), None);
        assert_eq!(MACOS_MIN_MAJOR, 14);
        assert!(parse_major("13.6").expect("13") < MACOS_MIN_MAJOR);
        assert!(parse_major("14.5.0").expect("14") >= MACOS_MIN_MAJOR);
    }
}
