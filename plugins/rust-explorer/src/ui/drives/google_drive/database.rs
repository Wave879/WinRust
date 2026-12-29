//! Optional Windows SQLite API. Open a short-lived read-only connection and query one
//! indexed property. No scans of synced files, persistent handles, logging or credentials.
use super::{Space, quota};
use std::{ffi::{CString, c_char, c_int, c_void}, path::Path, ptr, sync::OnceLock};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

type Handle = *mut c_void;
const SQLITE_OPEN_READONLY: c_int = 1;
const SQLITE_ROW: c_int = 100;
const SQLITE_BLOB: c_int = 4;

pub(super) fn read(path: &Path) -> Option<Space> {
    static LIB: OnceLock<usize> = OnceLock::new();
    let module = *LIB.get_or_init(|| {
        let dll: Vec<_> = "winsqlite3.dll".encode_utf16().chain([0]).collect();
        // Keep one reference for the lifetime of the process.
        unsafe { LoadLibraryExW(dll.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) as usize }
    }) as Handle;
    if module.is_null() { return None; }
    let name = CString::new(path.to_str()?).ok()?;
    let sql = c"SELECT value FROM main.properties WHERE property='driveway_account' AND length(value) BETWEEN 1 AND 65536 LIMIT 1";
    // Resolve every function before acquiring a connection. A missing export disables this feature.
    macro_rules! api {
        ($name:literal, $ty:ty) => {{
            let f = unsafe { GetProcAddress(module, concat!("sqlite3_", $name, "\0").as_ptr()) }?;
            unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(f) }
        }};
    }
    let open = api!("open_v2", unsafe extern "C" fn(*const c_char, *mut Handle, c_int, *const c_char) -> c_int);
    let close = api!("close", unsafe extern "C" fn(Handle) -> c_int);
    let prepare = api!("prepare_v2", unsafe extern "C" fn(Handle, *const c_char, c_int, *mut Handle, *mut *const c_char) -> c_int);
    let step = api!("step", unsafe extern "C" fn(Handle) -> c_int);
    let kind = api!("column_type", unsafe extern "C" fn(Handle, c_int) -> c_int);
    let blob = api!("column_blob", unsafe extern "C" fn(Handle, c_int) -> *const u8);
    let bytes = api!("column_bytes", unsafe extern "C" fn(Handle, c_int) -> c_int);
    let finalize = api!("finalize", unsafe extern "C" fn(Handle) -> c_int);
    let (mut db, mut stmt) = (ptr::null_mut(), ptr::null_mut());
    let mut result = None;
    // The blob belongs to the statement and is only borrowed until finalize. Even a failed
    // open can return a handle, so release both handles on every path after open.
    unsafe {
        if open(name.as_ptr(), &mut db, SQLITE_OPEN_READONLY, ptr::null()) == 0
            && prepare(db, sql.as_ptr(), -1, &mut stmt, ptr::null_mut()) == 0
            && step(stmt) == SQLITE_ROW && kind(stmt, 0) == SQLITE_BLOB
        {
            let data = blob(stmt, 0);
            let len = bytes(stmt, 0);
            if !data.is_null() && (1..=65536).contains(&len) {
                result = quota::parse(std::slice::from_raw_parts(data, len as usize));
            }
        }
        if !stmt.is_null() { finalize(stmt); }
        if !db.is_null() { close(db); }
    }
    result
}
