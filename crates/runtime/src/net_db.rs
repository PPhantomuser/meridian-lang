use std::ffi::{CStr, CString};
use std::io::Write;
use std::os::raw::{c_char, c_int, c_void};
use std::process::{Command, Stdio};

/// Performs an HTTP/HTTPS GET or POST request using the OS `curl` client.
pub fn http_request(
    method: &str,
    url: &str,
    body_and_type: Option<(&str, &str)>,
) -> Result<String, String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "-L", "--fail-with-body", "-X", method]);
    if let Some((body, content_type)) = body_and_type {
        cmd.args(["-H", &format!("Content-Type: {}", content_type)]);
        cmd.args(["--data-binary", "@-"]);
        cmd.arg(url);
        cmd.stdin(Stdio::piped());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("Failed to launch curl: {}", e))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(body.as_bytes())
                .map_err(|e| format!("Failed to write request body: {}", e))?;
        }
        let out = child
            .wait_with_output()
            .map_err(|e| format!("HTTP request failed: {}", e))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let body_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            Err(if err.is_empty() { body_str } else { err })
        }
    } else {
        cmd.arg(url);
        let out = cmd
            .output()
            .map_err(|e| format!("Failed to launch curl: {}", e))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let body_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
            Err(if err.is_empty() { body_str } else { err })
        }
    }
}

#[cfg(unix)]
extern "C" {
    fn dlopen(filename: *const c_char, flag: i32) -> *mut u8;
    fn dlsym(handle: *mut u8, symbol: *const c_char) -> *mut u8;
}

#[cfg(any(unix, windows))]
struct SqliteApi {
    open: unsafe extern "C" fn(*const c_char, *mut *mut c_void) -> c_int,
    exec: unsafe extern "C" fn(*mut c_void, *const c_char, *mut c_void, *mut c_void, *mut *mut c_char) -> c_int,
    prepare_v2: unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *mut *mut c_void, *mut *const c_char) -> c_int,
    step: unsafe extern "C" fn(*mut c_void) -> c_int,
    finalize: unsafe extern "C" fn(*mut c_void) -> c_int,
    column_count: unsafe extern "C" fn(*mut c_void) -> c_int,
    column_name: unsafe extern "C" fn(*mut c_void, c_int) -> *const c_char,
    column_text: unsafe extern "C" fn(*mut c_void, c_int) -> *const c_char,
    changes: unsafe extern "C" fn(*mut c_void) -> c_int,
    errmsg: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    free: unsafe extern "C" fn(*mut c_void),
}

#[cfg(any(unix, windows))]
unsafe fn sym_from_ptr<T>(p: *const c_void) -> Result<T, String> {
    if p.is_null() {
        Err("Missing sqlite3 symbol".to_string())
    } else {
        Ok(unsafe { std::mem::transmute_copy(&p) })
    }
}

#[cfg(unix)]
fn load_sqlite() -> Result<SqliteApi, String> {
    let candidates = [
        c"libsqlite3.dylib".as_ptr(),
        c"/usr/lib/libsqlite3.dylib".as_ptr(),
        c"libsqlite3.so.0".as_ptr(),
        c"libsqlite3.so".as_ptr(),
    ];
    let mut handle = std::ptr::null_mut();
    for &c in &candidates {
        handle = unsafe { dlopen(c, 1) };
        if !handle.is_null() {
            break;
        }
    }
    if handle.is_null() {
        return Err("libsqlite3 shared library not found on system".to_string());
    }
    unsafe fn sym<T>(h: *mut u8, name: &std::ffi::CStr) -> Result<T, String> {
        let p = dlsym(h, name.as_ptr());
        sym_from_ptr(p as *const c_void)
    }
    unsafe {
        Ok(SqliteApi {
            open: sym(handle, c"sqlite3_open")?,
            exec: sym(handle, c"sqlite3_exec")?,
            prepare_v2: sym(handle, c"sqlite3_prepare_v2")?,
            step: sym(handle, c"sqlite3_step")?,
            finalize: sym(handle, c"sqlite3_finalize")?,
            column_count: sym(handle, c"sqlite3_column_count")?,
            column_name: sym(handle, c"sqlite3_column_name")?,
            column_text: sym(handle, c"sqlite3_column_text")?,
            changes: sym(handle, c"sqlite3_changes")?,
            errmsg: sym(handle, c"sqlite3_errmsg")?,
            free: sym(handle, c"sqlite3_free")?,
        })
    }
}

#[cfg(windows)]
fn load_sqlite() -> Result<SqliteApi, String> {
    extern "system" {
        fn LoadLibraryA(lpLibFileName: *const c_char) -> *mut u8;
        fn GetProcAddress(hModule: *mut u8, lpProcName: *const c_char) -> *mut u8;
    }
    let candidates = [c"sqlite3.dll".as_ptr(), c"winsqlite3.dll".as_ptr()];
    let mut handle = std::ptr::null_mut();
    for &c in &candidates {
        handle = unsafe { LoadLibraryA(c) };
        if !handle.is_null() {
            break;
        }
    }
    if handle.is_null() {
        return Err("sqlite3.dll not found on Windows system".to_string());
    }
    unsafe fn sym<T>(h: *mut u8, name: &std::ffi::CStr) -> Result<T, String> {
        let p = GetProcAddress(h, name.as_ptr());
        sym_from_ptr(p as *const c_void)
    }
    unsafe {
        Ok(SqliteApi {
            open: sym(handle, c"sqlite3_open")?,
            exec: sym(handle, c"sqlite3_exec")?,
            prepare_v2: sym(handle, c"sqlite3_prepare_v2")?,
            step: sym(handle, c"sqlite3_step")?,
            finalize: sym(handle, c"sqlite3_finalize")?,
            column_count: sym(handle, c"sqlite3_column_count")?,
            column_name: sym(handle, c"sqlite3_column_name")?,
            column_text: sym(handle, c"sqlite3_column_text")?,
            changes: sym(handle, c"sqlite3_changes")?,
            errmsg: sym(handle, c"sqlite3_errmsg")?,
            free: sym(handle, c"sqlite3_free")?,
        })
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn sqlite_open(path: &str) -> Result<i64, String> {
    #[cfg(any(unix, windows))]
    {
        let api = load_sqlite()?;
        let c_path = CString::new(path).map_err(|_| "Invalid path".to_string())?;
        let mut db: *mut c_void = std::ptr::null_mut();
        let rc = unsafe { (api.open)(c_path.as_ptr(), &mut db) };
        if rc != 0 || db.is_null() {
            return Err("sqlite3_open failed".to_string());
        }
        Ok(db as i64)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err("sqlite_open is not supported on this target".to_string())
    }
}

pub fn sqlite_exec(db_handle: i64, sql: &str) -> Result<i64, String> {
    #[cfg(any(unix, windows))]
    {
        if db_handle == 0 {
            return Err("Invalid SQLite database handle".to_string());
        }
        let api = load_sqlite()?;
        let c_sql = CString::new(sql).map_err(|_| "Invalid SQL string".to_string())?;
        let mut err_ptr: *mut c_char = std::ptr::null_mut();
        let db = db_handle as *mut c_void;
        let rc = unsafe { (api.exec)(db, c_sql.as_ptr(), std::ptr::null_mut(), std::ptr::null_mut(), &mut err_ptr) };
        if rc != 0 {
            let msg = if err_ptr.is_null() {
                "sqlite3_exec failed".to_string()
            } else {
                let s = unsafe { CStr::from_ptr(err_ptr) }.to_string_lossy().into_owned();
                unsafe { (api.free)(err_ptr as *mut c_void) };
                s
            };
            return Err(msg);
        }
        Ok(unsafe { (api.changes)(db) } as i64)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (db_handle, sql);
        Err("sqlite_exec is not supported on this target".to_string())
    }
}

pub fn sqlite_query(db_handle: i64, sql: &str) -> Result<String, String> {
    #[cfg(any(unix, windows))]
    {
        if db_handle == 0 {
            return Err("Invalid SQLite database handle".to_string());
        }
        let api = load_sqlite()?;
        let c_sql = CString::new(sql).map_err(|_| "Invalid SQL string".to_string())?;
        let db = db_handle as *mut c_void;
        let mut stmt: *mut c_void = std::ptr::null_mut();
        let rc = unsafe { (api.prepare_v2)(db, c_sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) };
        if rc != 0 || stmt.is_null() {
            let msg = unsafe { CStr::from_ptr((api.errmsg)(db)) }.to_string_lossy().into_owned();
            return Err(msg);
        }

        let col_count = unsafe { (api.column_count)(stmt) };
        let mut rows_json = String::from("[");
        let mut first_row = true;
        loop {
            let step_rc = unsafe { (api.step)(stmt) };
            if step_rc == 100 {
                // SQLITE_ROW
                if !first_row {
                    rows_json.push(',');
                }
                first_row = false;
                rows_json.push('{');
                for c in 0..col_count {
                    if c > 0 {
                        rows_json.push(',');
                    }
                    let name_ptr = unsafe { (api.column_name)(stmt, c) };
                    let col_name = if name_ptr.is_null() {
                        format!("col{}", c)
                    } else {
                        unsafe { CStr::from_ptr(name_ptr) }.to_string_lossy().into_owned()
                    };
                    let val_ptr = unsafe { (api.column_text)(stmt, c) };
                    rows_json.push_str(&json_escape(&col_name));
                    rows_json.push(':');
                    if val_ptr.is_null() {
                        rows_json.push_str("null");
                    } else {
                        let val_s = unsafe { CStr::from_ptr(val_ptr) }.to_string_lossy();
                        rows_json.push_str(&json_escape(&val_s));
                    }
                }
                rows_json.push('}');
            } else if step_rc == 101 {
                // SQLITE_DONE
                break;
            } else {
                let msg = unsafe { CStr::from_ptr((api.errmsg)(db)) }.to_string_lossy().into_owned();
                unsafe { (api.finalize)(stmt) };
                return Err(msg);
            }
        }
        unsafe { (api.finalize)(stmt) };
        rows_json.push(']');
        Ok(rows_json)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (db_handle, sql);
        Err("sqlite_query is not supported on this target".to_string())
    }
}
