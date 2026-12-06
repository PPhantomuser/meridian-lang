use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::ffi::CStr;
use std::os::raw::c_char;
use std::sync::atomic::{AtomicUsize, Ordering};

#[repr(C, align(16))]
struct ArcHeader {
    refcount: AtomicUsize,
    payload_size: usize,
}

const HEADER_SIZE: usize = std::mem::size_of::<ArcHeader>();
const HEADER_ALIGN: usize = 16;

/// Allocates a zero-initialized ARC-managed block and returns a pointer to its payload.
///
/// # Safety
/// The returned pointer must be managed via `meridian_retain` / `meridian_release`.
#[no_mangle]
pub unsafe extern "C" fn meridian_alloc(size: usize) -> *mut u8 {
    let total = match HEADER_SIZE.checked_add(size) {
        Some(t) => t,
        None => return std::ptr::null_mut(),
    };
    let layout = match Layout::from_size_align(total, HEADER_ALIGN) {
        Ok(l) => l,
        Err(_) => return std::ptr::null_mut(),
    };
    let raw = unsafe { alloc_zeroed(layout) };
    if raw.is_null() {
        return std::ptr::null_mut();
    }
    let header = raw as *mut ArcHeader;
    unsafe {
        (*header).refcount = AtomicUsize::new(1);
        (*header).payload_size = size;
        raw.add(HEADER_SIZE)
    }
}

/// Increments the reference count of an ARC-managed payload pointer.
///
/// # Safety
/// `payload` must be null or a pointer previously returned by `meridian_alloc`.
#[no_mangle]
pub unsafe extern "C" fn meridian_retain(payload: *mut u8) {
    if payload.is_null() {
        return;
    }
    let header = unsafe { payload.sub(HEADER_SIZE) as *const ArcHeader };
    unsafe {
        (*header).refcount.fetch_add(1, Ordering::Relaxed);
    }
}

/// Decrements the reference count of an ARC-managed payload pointer and frees it at zero.
///
/// # Safety
/// `payload` must be null or a pointer previously returned by `meridian_alloc`.
#[no_mangle]
pub unsafe extern "C" fn meridian_release(payload: *mut u8) {
    if payload.is_null() {
        return;
    }
    let raw = unsafe { payload.sub(HEADER_SIZE) };
    let header = raw as *const ArcHeader;
    let prev = unsafe { (*header).refcount.fetch_sub(1, Ordering::Release) };
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        let size = unsafe { (*header).payload_size };
        if let Ok(layout) = Layout::from_size_align(HEADER_SIZE + size, HEADER_ALIGN) {
            unsafe { dealloc(raw, layout) };
        }
    }
}

/// Returns the current reference count for an ARC-managed payload pointer (0 if null).
///
/// # Safety
/// `payload` must be null or a pointer previously returned by `meridian_alloc`.
#[no_mangle]
pub unsafe extern "C" fn meridian_refcount(payload: *const u8) -> usize {
    if payload.is_null() {
        return 0;
    }
    let header = unsafe { payload.sub(HEADER_SIZE) as *const ArcHeader };
    unsafe { (*header).refcount.load(Ordering::Acquire) }
}

#[no_mangle]
pub extern "C" fn print_f64(val: f64) {
    println!("{}", val);
}

#[no_mangle]
pub extern "C" fn print_i64(val: i64) {
    println!("{}", val);
}

#[no_mangle]
pub extern "C" fn print_bool(val: i64) {
    println!("{}", val != 0);
}

/// Prints a NUL-terminated C string followed by a newline.
///
/// # Safety
/// `val` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn print_str(val: *const c_char) {
    if val.is_null() {
        println!();
        return;
    }
    if let Ok(s) = unsafe { CStr::from_ptr(val) }.to_str() {
        println!("{}", s);
    }
}

/// Returns 1 if the NUL-terminated file path exists, 0 otherwise.
///
/// # Safety
/// `path` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_file_exists(path: *const c_char) -> i64 {
    if path.is_null() {
        return 0;
    }
    match unsafe { CStr::from_ptr(path) }.to_str() {
        Ok(p) if std::path::Path::new(p).exists() => 1,
        _ => 0,
    }
}

/// Returns 1 if `haystack` contains `needle`, 0 otherwise.
///
/// # Safety
/// Both pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_contains(
    haystack: *const c_char,
    needle: *const c_char,
) -> i64 {
    if haystack.is_null() || needle.is_null() {
        return 0;
    }
    let h = unsafe { CStr::from_ptr(haystack) }.to_str();
    let n = unsafe { CStr::from_ptr(needle) }.to_str();
    match (h, n) {
        (Ok(h), Ok(n)) if h.contains(n) => 1,
        _ => 0,
    }
}

/// Aborts the process if `cond == 0`.
#[no_mangle]
pub extern "C" fn meridian_assert(cond: i64) {
    if cond == 0 {
        eprintln!("Assertion failed");
        std::process::abort();
    }
}

/// Returns the length of an AOT array `{ data_ptr, len, cap }`.
///
/// # Safety
/// `arr_ptr` must be a valid pointer to an AOT array header.
#[no_mangle]
pub unsafe extern "C" fn meridian_array_len(arr_ptr: *const i64) -> i64 {
    if arr_ptr.is_null() {
        return 0;
    }
    unsafe { *arr_ptr.add(1) }
}

/// Pushes `val` onto an AOT array `{ data_ptr, len, cap }`, reallocating if full.
///
/// # Safety
/// `arr_ptr` must be a valid pointer to an AOT array header.
#[no_mangle]
pub unsafe extern "C" fn meridian_array_push(arr_ptr: *mut i64, val: i64) -> i64 {
    if arr_ptr.is_null() {
        return 0;
    }
    let data_ptr = unsafe { *arr_ptr } as *mut i64;
    let len = unsafe { *arr_ptr.add(1) };
    let cap = unsafe { *arr_ptr.add(2) };
    if len >= cap {
        let new_cap = if cap <= 0 { 4 } else { cap * 2 };
        let new_data = unsafe { meridian_alloc((new_cap as usize) * 8) } as *mut i64;
        if !data_ptr.is_null() && len > 0 {
            unsafe { std::ptr::copy_nonoverlapping(data_ptr, new_data, len as usize) };
        }
        unsafe {
            *arr_ptr = new_data as i64;
            *arr_ptr.add(2) = new_cap;
        }
    }
    let cur_data = unsafe { *arr_ptr } as *mut i64;
    unsafe {
        *cur_data.add(len as usize) = val;
        *arr_ptr.add(1) = len + 1;
    }
    0
}

/// Pops the last element from an AOT array and returns `Option<i64>` (`{ tag, val }`).
///
/// # Safety
/// `arr_ptr` must be a valid pointer to an AOT array header.
#[no_mangle]
pub unsafe extern "C" fn meridian_array_pop(arr_ptr: *mut i64) -> i64 {
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    if arr_ptr.is_null() {
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = 0;
        }
        return enum_ptr as i64;
    }
    let len = unsafe { *arr_ptr.add(1) };
    if len <= 0 {
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = 0;
        }
    } else {
        let new_len = len - 1;
        let data_ptr = unsafe { *arr_ptr } as *const i64;
        let val = unsafe { *data_ptr.add(new_len as usize) };
        unsafe {
            *arr_ptr.add(1) = new_len;
            *enum_ptr = 0;
            *enum_ptr.add(1) = val;
        }
    }
    enum_ptr as i64
}

/// Returns the byte length of a NUL-terminated C string.
///
/// # Safety
/// `s` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_len(s: *const c_char) -> i64 {
    if s.is_null() {
        return 0;
    }
    unsafe { CStr::from_ptr(s) }.to_bytes().len() as i64
}

/// Returns a newly allocated trimmed copy of a NUL-terminated C string.
///
/// # Safety
/// `s` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_trim(s: *const c_char) -> *const c_char {
    let trimmed = if s.is_null() {
        ""
    } else {
        unsafe { CStr::from_ptr(s) }.to_str().unwrap_or("").trim()
    };
    let bytes = trimmed.as_bytes();
    let out = unsafe { meridian_alloc(bytes.len() + 1) };
    if !bytes.is_empty() {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
    }
    unsafe { *out.add(bytes.len()) = 0 };
    out as *const c_char
}

fn alloc_c_string(s: &str) -> *const c_char {
    let bytes = s.as_bytes();
    let out = unsafe { meridian_alloc(bytes.len() + 1) };
    if !bytes.is_empty() {
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, bytes.len()) };
    }
    unsafe { *out.add(bytes.len()) = 0 };
    out as *const c_char
}

#[no_mangle]
pub extern "C" fn meridian_assert_i64(cond: i64) -> i64 {
    meridian_assert(cond);
    0
}

#[no_mangle]
pub extern "C" fn meridian_assert_eq_i64(a: i64, b: i64) -> i64 {
    if a != b {
        eprintln!("Assertion failed: {} != {}", a, b);
        std::process::abort();
    }
    0
}

/// Asserts two NUL-terminated C strings are equal, aborting otherwise.
///
/// # Safety
/// Both pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_assert_eq_str(a: *const c_char, b: *const c_char) -> i64 {
    let sa = if a.is_null() { "" } else { unsafe { CStr::from_ptr(a) }.to_str().unwrap_or("") };
    let sb = if b.is_null() { "" } else { unsafe { CStr::from_ptr(b) }.to_str().unwrap_or("") };
    if sa != sb {
        eprintln!("Assertion failed: {:?} != {:?}", sa, sb);
        std::process::abort();
    }
    0
}

/// Concatenates two NUL-terminated C strings into a newly allocated C string.
///
/// # Safety
/// Both pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_concat(a: *const c_char, b: *const c_char) -> *const c_char {
    let sa = if a.is_null() { "" } else { unsafe { CStr::from_ptr(a) }.to_str().unwrap_or("") };
    let sb = if b.is_null() { "" } else { unsafe { CStr::from_ptr(b) }.to_str().unwrap_or("") };
    let mut joined = String::with_capacity(sa.len() + sb.len());
    joined.push_str(sa);
    joined.push_str(sb);
    alloc_c_string(&joined)
}

/// Returns 1 if two NUL-terminated C strings are equal, 0 otherwise.
///
/// # Safety
/// Both pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_eq(a: *const c_char, b: *const c_char) -> i64 {
    let sa = if a.is_null() { "" } else { unsafe { CStr::from_ptr(a) }.to_str().unwrap_or("") };
    let sb = if b.is_null() { "" } else { unsafe { CStr::from_ptr(b) }.to_str().unwrap_or("") };
    if sa == sb { 1.0_f64.to_bits() as i64 } else { 0 }
}

/// Returns 1.0 (bits) if two NUL-terminated C strings are not equal, 0 otherwise.
///
/// # Safety
/// Both pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_ne(a: *const c_char, b: *const c_char) -> i64 {
    if unsafe { meridian_string_eq(a, b) } == 0 { 1.0_f64.to_bits() as i64 } else { 0 }
}

/// Replaces all occurrences of `from` with `to` in `s`.
///
/// # Safety
/// All pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_replace(
    s: *const c_char,
    from: *const c_char,
    to: *const c_char,
) -> *const c_char {
    let ss = if s.is_null() { "" } else { unsafe { CStr::from_ptr(s) }.to_str().unwrap_or("") };
    let sf = if from.is_null() { "" } else { unsafe { CStr::from_ptr(from) }.to_str().unwrap_or("") };
    let st = if to.is_null() { "" } else { unsafe { CStr::from_ptr(to) }.to_str().unwrap_or("") };
    alloc_c_string(&ss.replace(sf, st))
}

#[no_mangle]
pub extern "C" fn meridian_time_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone)]
enum AotJsonValue {
    Str(String),
    Int(i64),
}

struct AotHashMap {
    map: std::collections::HashMap<String, AotJsonValue>,
}

#[no_mangle]
pub extern "C" fn meridian_hashmap_new() -> i64 {
    let boxed = Box::new(AotHashMap {
        map: std::collections::HashMap::new(),
    });
    Box::into_raw(boxed) as i64
}

/// Inserts a string value into an AOT HashMap.
///
/// # Safety
/// `map_ptr` must be from `meridian_hashmap_new`; `key` and `val` must be valid C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_hashmap_insert_str(
    map_ptr: i64,
    key: *const c_char,
    val: *const c_char,
) -> i64 {
    if map_ptr == 0 || key.is_null() {
        return 0;
    }
    let hm = unsafe { &mut *(map_ptr as *mut AotHashMap) };
    let k = unsafe { CStr::from_ptr(key) }.to_str().unwrap_or("").to_string();
    let v = if val.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(val) }.to_str().unwrap_or("").to_string()
    };
    hm.map.insert(k, AotJsonValue::Str(v));
    0
}

/// Inserts an integer value into an AOT HashMap.
///
/// # Safety
/// `map_ptr` must be from `meridian_hashmap_new`; `key` must be a valid C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_hashmap_insert_int(
    map_ptr: i64,
    key: *const c_char,
    val: i64,
) -> i64 {
    if map_ptr == 0 || key.is_null() {
        return 0;
    }
    let hm = unsafe { &mut *(map_ptr as *mut AotHashMap) };
    let k = unsafe { CStr::from_ptr(key) }.to_str().unwrap_or("").to_string();
    hm.map.insert(k, AotJsonValue::Int(val));
    0
}

/// Gets a value from an AOT HashMap as `Option` (`{ tag, val }`).
///
/// # Safety
/// `map_ptr` must be from `meridian_hashmap_new`; `key` must be a valid C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_hashmap_get(map_ptr: i64, key: *const c_char) -> i64 {
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    if map_ptr == 0 || key.is_null() {
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = 0;
        }
        return enum_ptr as i64;
    }
    let hm = unsafe { &*(map_ptr as *const AotHashMap) };
    let k = unsafe { CStr::from_ptr(key) }.to_str().unwrap_or("");
    match hm.map.get(k) {
        Some(AotJsonValue::Str(s)) => unsafe {
            *enum_ptr = 0;
            *enum_ptr.add(1) = alloc_c_string(s) as i64;
        },
        Some(AotJsonValue::Int(n)) => unsafe {
            *enum_ptr = 0;
            *enum_ptr.add(1) = *n;
        },
        None => unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = 0;
        },
    }
    enum_ptr as i64
}

/// Serializes an `AotHashMap` into a JSON C string.
///
/// # Safety
/// `map_ptr` must be from `meridian_hashmap_new`.
#[no_mangle]
pub unsafe extern "C" fn meridian_json_stringify(map_ptr: i64) -> *const c_char {
    if map_ptr == 0 {
        return alloc_c_string("null");
    }
    let hm = unsafe { &*(map_ptr as *const AotHashMap) };
    let mut out = String::from("{");
    for (i, (k, v)) in hm.map.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        out.push_str(&k.replace('\\', "\\\\").replace('"', "\\\""));
        out.push_str("\":");
        match v {
            AotJsonValue::Str(s) => {
                out.push('"');
                out.push_str(&s.replace('\\', "\\\\").replace('"', "\\\""));
                out.push('"');
            }
            AotJsonValue::Int(n) => {
                out.push_str(&n.to_string());
            }
        }
    }
    out.push('}');
    alloc_c_string(&out)
}

#[no_mangle]
pub extern "C" fn meridian_vecdeque_new() -> i64 {
    let boxed = Box::<std::collections::VecDeque<i64>>::default();
    Box::into_raw(boxed) as i64
}

/// Pushes a 64-bit value to the back of an AOT `VecDeque`.
///
/// # Safety
/// `q_ptr` must be from `meridian_vecdeque_new`.
#[no_mangle]
pub unsafe extern "C" fn meridian_vecdeque_push_back(q_ptr: i64, val: i64) -> i64 {
    if q_ptr != 0 {
        let q = unsafe { &mut *(q_ptr as *mut std::collections::VecDeque<i64>) };
        q.push_back(val);
    }
    0
}

/// Pops from the front of an AOT `VecDeque`, returning `Option` (`{ tag, val }`).
///
/// # Safety
/// `q_ptr` must be from `meridian_vecdeque_new`.
#[no_mangle]
pub unsafe extern "C" fn meridian_vecdeque_pop_front(q_ptr: i64) -> i64 {
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    if q_ptr == 0 {
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = 0;
        }
        return enum_ptr as i64;
    }
    let q = unsafe { &mut *(q_ptr as *mut std::collections::VecDeque<i64>) };
    match q.pop_front() {
        Some(v) => unsafe {
            *enum_ptr = 0;
            *enum_ptr.add(1) = v;
        },
        None => unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = 0;
        },
    }
    enum_ptr as i64
}

#[cfg(unix)]
extern "C" {
    fn dlopen(filename: *const c_char, flag: i32) -> *mut u8;
    fn dlsym(handle: *mut u8, symbol: *const c_char) -> *mut u8;
    fn dlerror() -> *const c_char;
}

/// Opens a shared library and returns `Result<Library, String>` (`{ tag, val }`).
///
/// # Safety
/// `path` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_dlopen(path: *const c_char) -> i64 {
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    #[cfg(unix)]
    {
        let handle = unsafe { dlopen(path, 1) }; // RTLD_LAZY = 1
        if handle.is_null() {
            let err_c = unsafe { dlerror() };
            let msg = if err_c.is_null() {
                "Failed to load library".to_string()
            } else {
                unsafe { CStr::from_ptr(err_c) }.to_string_lossy().into_owned()
            };
            unsafe {
                *enum_ptr = 1;
                *enum_ptr.add(1) = alloc_c_string(&msg) as i64;
            }
        } else {
            unsafe {
                *enum_ptr = 0;
                *enum_ptr.add(1) = handle as i64;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = alloc_c_string("dlopen unsupported on non-unix") as i64;
        }
    }
    enum_ptr as i64
}

struct AotDlsymFn {
    ptr: *mut u8,
    sig: String,
}

/// Resolves a symbol in a shared library, returning `Option<Function>` (`{ tag, val }`).
///
/// # Safety
/// `sym` and `sig` must be valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_dlsym(lib: i64, sym: *const c_char, sig: *const c_char) -> i64 {
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    #[cfg(unix)]
    {
        if lib == 0 || sym.is_null() {
            unsafe {
                *enum_ptr = 1;
                *enum_ptr.add(1) = 0;
            }
            return enum_ptr as i64;
        }
        let ptr = unsafe { dlsym(lib as *mut u8, sym) };
        if ptr.is_null() {
            unsafe {
                *enum_ptr = 1;
                *enum_ptr.add(1) = 0;
            }
        } else {
            let sig_str = if sig.is_null() {
                String::new()
            } else {
                unsafe { CStr::from_ptr(sig) }.to_string_lossy().into_owned()
            };
            let boxed = Box::new(AotDlsymFn { ptr, sig: sig_str });
            unsafe {
                *enum_ptr = 0;
                *enum_ptr.add(1) = Box::into_raw(boxed) as i64;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (lib, sym, sig);
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = 0;
        }
    }
    enum_ptr as i64
}

/// Invokes a resolved C function with arguments from `VecDeque`, returning `Result`.
///
/// # Safety
/// `fn_ptr` must be from `meridian_dlsym`, and `args_ptr` from `meridian_vecdeque_new`.
#[no_mangle]
pub unsafe extern "C" fn meridian_dlcall(fn_ptr: i64, args_ptr: i64) -> i64 {
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    if fn_ptr == 0 || args_ptr == 0 {
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = alloc_c_string("Invalid FFI handle") as i64;
        }
        return enum_ptr as i64;
    }
    let f = unsafe { &*(fn_ptr as *const AotDlsymFn) };
    let q = unsafe { &*(args_ptr as *const std::collections::VecDeque<i64>) };
    if f.sig == "f64,f64->f64" && q.len() >= 2 {
        let a = f64::from_bits(q[0] as u64);
        let b = f64::from_bits(q[1] as u64);
        let func: extern "C" fn(f64, f64) -> f64 = unsafe { std::mem::transmute(f.ptr) };
        let res = func(a, b);
        unsafe {
            *enum_ptr = 0;
            *enum_ptr.add(1) = res.to_bits() as i64;
        }
    } else {
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = alloc_c_string("Unsupported FFI signature in AOT") as i64;
        }
    }
    enum_ptr as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;

    #[test]
    fn test_arc_alloc_retain_release_lifecycle() {
        unsafe {
            let ptr = meridian_alloc(32);
            assert!(!ptr.is_null());
            assert_eq!(meridian_refcount(ptr), 1);

            meridian_retain(ptr);
            assert_eq!(meridian_refcount(ptr), 2);

            meridian_release(ptr);
            assert_eq!(meridian_refcount(ptr), 1);

            meridian_release(ptr);

            // Null pointers must be safe no-ops
            meridian_retain(std::ptr::null_mut());
            meridian_release(std::ptr::null_mut());
            assert_eq!(meridian_refcount(std::ptr::null()), 0);
        }
    }

    #[test]
    fn test_runtime_helpers() {
        let h = CString::new("hello meridian").unwrap();
        let n = CString::new("meridian").unwrap();
        let miss = CString::new("python").unwrap();
        unsafe {
            assert_eq!(meridian_string_contains(h.as_ptr(), n.as_ptr()), 1);
            assert_eq!(meridian_string_contains(h.as_ptr(), miss.as_ptr()), 0);
            assert_eq!(meridian_file_exists(std::ptr::null()), 0);
        }
    }
}
