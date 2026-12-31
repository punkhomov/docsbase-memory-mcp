//! `SQLite` 3.54+ forces an immutable pager's native descriptor to read-only.
//! An exclusive POSIX lock needs write access. Keep the immutable pager and
//! intercept only the opening of its single, existing main database file.

use std::ffi::{CStr, c_int};
use std::ptr;
use std::sync::OnceLock;

use rusqlite::ffi;

use super::{NativeVfs, Observed, Why};

pub(super) const NAME: &CStr = c"docsbase-inspect-v1";

/// The address is only used for identity comparison, never dereferenced.
#[derive(Clone, Copy)]
pub(super) struct Registration {
    pub(super) address: usize,
    pub(super) native: NativeVfs,
}

pub(super) fn registration() -> Observed<Registration> {
    static REGISTERED: OnceLock<Observed<Registration>> = OnceLock::new();
    *REGISTERED.get_or_init(register)
}

fn register() -> Observed<Registration> {
    // SAFETY: null asks SQLite for its default VFS. Both supported bundled
    // implementations are static. This module never replaces the default.
    let parent = unsafe { ffi::sqlite3_vfs_find(ptr::null()) };
    // SAFETY: SQLite owns the live table. Read immutable fields individually,
    // never its pNext link (another registration can mutate that field).
    if parent.is_null() || unsafe { (*parent).zName.is_null() || (*parent).iVersion < 2 } {
        return Err(Why::UnsupportedVfs);
    }
    // SAFETY: SQLite's registered names are non-null, NUL-terminated strings.
    let native = match unsafe { CStr::from_ptr((*parent).zName) }.to_bytes() {
        b"unix" => NativeVfs::Unix,
        b"win32" => NativeVfs::Windows,
        _ => return Err(Why::UnsupportedVfs),
    };
    // SAFETY: NAME is static. Do not shadow any other registration.
    if !unsafe { ffi::sqlite3_vfs_find(NAME.as_ptr()) }.is_null() {
        return Err(Why::UnsupportedVfs);
    }
    // SAFETY: copy only the native descriptor layout and v1/v2 services
    // supported by both bundled backends. The file itself remains native.
    // pAppData is reserved here for the parent passed to its xOpen.
    let adapter = unsafe {
        ffi::sqlite3_vfs {
            iVersion: 2,
            szOsFile: (*parent).szOsFile,
            mxPathname: (*parent).mxPathname,
            pNext: ptr::null_mut(),
            zName: NAME.as_ptr(),
            pAppData: parent.cast(),
            xOpen: Some(open),
            xDelete: None,
            xAccess: (*parent).xAccess,
            xFullPathname: (*parent).xFullPathname,
            // SQLite calls these directly if a host enables extensions.
            // The inspector itself never enables extension loading.
            xDlOpen: (*parent).xDlOpen,
            xDlError: (*parent).xDlError,
            xDlSym: (*parent).xDlSym,
            xDlClose: (*parent).xDlClose,
            xRandomness: (*parent).xRandomness,
            xSleep: (*parent).xSleep,
            xCurrentTime: (*parent).xCurrentTime,
            xGetLastError: (*parent).xGetLastError,
            xCurrentTimeInt64: (*parent).xCurrentTimeInt64,
            xSetSystemCall: None,
            xGetSystemCall: None,
            xNextSystemCall: None,
        }
    };
    // SQLite retains this one process-lifetime table. No paths, file handles
    // or per-connection state are stored in it.
    let table = Box::into_raw(Box::new(adapter));
    // SAFETY: SQLite receives a stable, uniquely owned table and a static
    // name. It owns the list links from now on. Zero keeps it non-default.
    if unsafe { ffi::sqlite3_vfs_register(table, 0) } != ffi::SQLITE_OK {
        // SAFETY: registration failed, so SQLite retained no pointer.
        drop(unsafe { Box::from_raw(table) });
        return Err(Why::UnsupportedVfs);
    }
    Ok(Registration {
        address: table.addr(),
        native,
    })
}

/// # Safety
/// Called only by SQLite with the registered adapter and an output file
/// allocation of at least the parent's szOsFile bytes.
unsafe extern "C" fn open(
    vfs: *mut ffi::sqlite3_vfs,
    filename: ffi::sqlite3_filename,
    file: *mut ffi::sqlite3_file,
    flags: c_int,
    out: *mut c_int,
) -> c_int {
    const EXPECTED: c_int = ffi::SQLITE_OPEN_MAIN_DB
        | ffi::SQLITE_OPEN_URI
        | ffi::SQLITE_OPEN_NOFOLLOW
        | ffi::SQLITE_OPEN_READONLY;
    // SAFETY: xOpen must leave pMethods null on failure.
    unsafe { (*file).pMethods = ptr::null() };
    if flags != EXPECTED || filename.is_null()
        // SAFETY: the main URI filename was constructed by SQLite. The
        // parameter name is static, and no pointer is retained.
        || unsafe { ffi::sqlite3_uri_boolean(filename, c"immutable".as_ptr(), 0) } == 0
        // SAFETY: the same live URI must have no second parameter.
        || !unsafe { ffi::sqlite3_uri_key(filename, 1) }.is_null()
    {
        return ffi::SQLITE_CANTOPEN;
    }
    // SAFETY: registration stores the static parent, whose xOpen uses its
    // original pAppData and method finder on every supported OS.
    let parent = unsafe { (*vfs).pAppData.cast::<ffi::sqlite3_vfs>() };
    // SAFETY: the parent outlives every invocation of this callback.
    let Some(native_open) = (unsafe { (*parent).xOpen }) else {
        return ffi::SQLITE_CANTOPEN;
    };
    let native_flags = (flags & !ffi::SQLITE_OPEN_READONLY) | ffi::SQLITE_OPEN_READWRITE;
    // SAFETY: same file layout, filename lifetime and output flags as the
    // native call. SQLite still sees immutable=1 and owns xClose and locking.
    unsafe { native_open(parent, filename, file, native_flags, out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::{Connection, OpenFlags};

    #[test]
    fn only_the_inspector_uses_the_adapter_and_it_cannot_create_files() {
        // SAFETY: query the installed default without modifying the VFS list.
        let default = unsafe { ffi::sqlite3_vfs_find(ptr::null()) };
        let adapter = registration().unwrap();
        assert_ne!(default.addr(), adapter.address);
        assert_eq!(registration().unwrap().address, adapter.address);
        // SAFETY: same query after registration.
        assert_eq!(unsafe { ffi::sqlite3_vfs_find(ptr::null()) }, default);

        let cache = tempfile::tempdir().unwrap();
        let file = cache.path().canonicalize().unwrap().join("inspect.db");
        let uri = super::super::immutable_uri(&file).unwrap();
        let flags = OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NOFOLLOW
            | OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE;
        assert!(Connection::open_with_flags_and_vfs(&uri, flags, NAME).is_err());
        assert!(!file.exists());
        let writer = Connection::open(&file).unwrap();
        writer.execute_batch("CREATE TABLE example(x)").unwrap();
        drop(writer);
        assert!(Connection::open_with_flags_and_vfs(&file, flags, NAME).is_err());
        let read_only = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NOFOLLOW;
        let mutable = uri.replace("immutable=1", "immutable=0");
        assert!(Connection::open_with_flags_and_vfs(mutable, read_only, NAME).is_err());
        assert!(
            Connection::open_with_flags_and_vfs(format!("{uri}&nolock=1"), read_only, NAME)
                .is_err()
        );
        let before = std::fs::read(&file).unwrap();
        let connection = Connection::open_with_flags_and_vfs(&uri, flags, NAME).unwrap();
        assert!(connection.is_readonly("main").unwrap());
        assert!(
            connection
                .execute("INSERT INTO example VALUES (1)", [])
                .is_err()
        );
        drop(connection);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 1);
    }
}
