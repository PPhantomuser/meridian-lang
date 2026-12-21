use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::collections::HashMap;
use std::ffi::CStr;
use std::os::raw::c_char;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

pub mod crypto;
pub mod net_db;
pub mod net_v040;
pub mod py_bridge;
pub mod regex_lite;
pub mod time_ext;

#[repr(C, align(16))]
struct ArcHeader {
    refcount: AtomicUsize,
    payload_size: usize,
}

const HEADER_SIZE: usize = std::mem::size_of::<ArcHeader>();
const HEADER_ALIGN: usize = 16;

pub const CAP_FS: u64 = 1;
pub const CAP_NET: u64 = 2;
pub const CAP_RUN: u64 = 4;
pub const CAP_FFI: u64 = 8;
pub const CAP_ALL: u64 = 15;

static AOT_CAPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(CAP_ALL);

#[no_mangle]
pub extern "C" fn meridian_set_caps(mask: u64) {
    AOT_CAPS.store(mask, Ordering::Relaxed);
}

fn meridian_has_cap(cap: u64) -> bool {
    (AOT_CAPS.load(Ordering::Relaxed) & cap) != 0
}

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
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_FS == 0 {
        eprintln!("PermissionDenied: 'file_exists' requires --allow-fs");
        std::process::abort();
    }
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
pub extern "C" fn meridian_int_to_string(v: i64) -> *const c_char {
    alloc_c_string(&v.to_string())
}

#[no_mangle]
pub extern "C" fn meridian_number_to_string(bits: i64) -> *const c_char {
    let f = f64::from_bits(bits as u64);
    alloc_c_string(&f.to_string())
}

#[no_mangle]
pub extern "C" fn meridian_bool_to_string(v: i64) -> *const c_char {
    alloc_c_string(if v != 0 { "true" } else { "false" })
}

/// Returns the C string unchanged for `.to_string()` on `String`.
///
/// # Safety
/// `s` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_to_string(s: *const c_char) -> *const c_char {
    if s.is_null() {
        alloc_c_string("")
    } else {
        s
    }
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
    Map(i64),
    Arr(i64),
}

struct AotHashMap {
    map: std::collections::HashMap<String, AotJsonValue>,
}

static HASHMAP_PTRS: OnceLock<Mutex<std::collections::HashSet<usize>>> = OnceLock::new();

fn hashmap_registry() -> &'static Mutex<std::collections::HashSet<usize>> {
    HASHMAP_PTRS.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

#[no_mangle]
pub extern "C" fn meridian_hashmap_new() -> i64 {
    let boxed = Box::new(AotHashMap {
        map: std::collections::HashMap::new(),
    });
    let ptr = Box::into_raw(boxed) as usize;
    if let Ok(mut reg) = hashmap_registry().lock() {
        reg.insert(ptr);
    }
    ptr as i64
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
        Some(AotJsonValue::Map(p)) | Some(AotJsonValue::Arr(p)) => unsafe {
            *enum_ptr = 0;
            *enum_ptr.add(1) = *p;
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
    let is_map = hashmap_registry()
        .lock()
        .map(|reg| reg.contains(&(map_ptr as usize)))
        .unwrap_or(false);
    if !is_map {
        return alloc_c_string(&map_ptr.to_string());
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
            AotJsonValue::Map(p) => {
                let nested = unsafe { meridian_json_stringify(*p) };
                if !nested.is_null() {
                    if let Ok(s) = unsafe { CStr::from_ptr(nested) }.to_str() {
                        out.push_str(s);
                    }
                } else {
                    out.push_str("null");
                }
            }
            AotJsonValue::Arr(p) => {
                let arr_ptr = *p as *const i64;
                out.push('[');
                if !arr_ptr.is_null() {
                    let data_ptr = unsafe { *arr_ptr } as *const i64;
                    let len = unsafe { *arr_ptr.add(1) };
                    if !data_ptr.is_null() && len > 0 {
                        for j in 0..len {
                            if j > 0 {
                                out.push(',');
                            }
                            let elem = unsafe { *data_ptr.add(j as usize) };
                            out.push_str(&elem.to_string());
                        }
                    }
                }
                out.push(']');
            }
        }
    }
    out.push('}');
    alloc_c_string(&out)
}

static VECDEQUE_PTRS: OnceLock<Mutex<std::collections::HashSet<usize>>> = OnceLock::new();

fn vecdeque_registry() -> &'static Mutex<std::collections::HashSet<usize>> {
    VECDEQUE_PTRS.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

#[no_mangle]
pub extern "C" fn meridian_vecdeque_new() -> i64 {
    let boxed = Box::<std::collections::VecDeque<i64>>::default();
    let ptr = Box::into_raw(boxed) as usize;
    if let Ok(mut reg) = vecdeque_registry().lock() {
        reg.insert(ptr);
    }
    ptr as i64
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

#[cfg(windows)]
extern "system" {
    fn LoadLibraryA(lpLibFileName: *const c_char) -> *mut u8;
    fn GetProcAddress(hModule: *mut u8, lpProcName: *const c_char) -> *mut u8;
}

/// Opens a shared library and returns `Result<Library, String>` (`{ tag, val }`).
///
/// # Safety
/// `path` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_dlopen(path: *const c_char) -> i64 {
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_FFI == 0 {
        eprintln!("PermissionDenied: 'dlopen' requires --allow-ffi");
        std::process::abort();
    }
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
    #[cfg(windows)]
    {
        let handle = if path.is_null() {
            std::ptr::null_mut()
        } else {
            unsafe { LoadLibraryA(path) }
        };
        if handle.is_null() {
            unsafe {
                *enum_ptr = 1;
                *enum_ptr.add(1) = alloc_c_string("LoadLibraryA failed to load DLL") as i64;
            }
        } else {
            unsafe {
                *enum_ptr = 0;
                *enum_ptr.add(1) = handle as i64;
            }
        }
    }
    #[cfg(all(not(unix), not(windows)))]
    {
        let _ = path;
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = alloc_c_string("dlopen unsupported on this target") as i64;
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
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_FFI == 0 {
        eprintln!("PermissionDenied: 'dlsym' requires --allow-ffi");
        std::process::abort();
    }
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
    #[cfg(windows)]
    {
        if lib == 0 || sym.is_null() {
            unsafe {
                *enum_ptr = 1;
                *enum_ptr.add(1) = 0;
            }
            return enum_ptr as i64;
        }
        let ptr = unsafe { GetProcAddress(lib as *mut u8, sym) };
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
    #[cfg(all(not(unix), not(windows)))]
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
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_FFI == 0 {
        eprintln!("PermissionDenied: 'dlcall' requires --allow-ffi");
        std::process::abort();
    }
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
    let ok = match f.sig.as_str() {
        "->i64" => {
            let func: extern "C" fn() -> i64 = unsafe { std::mem::transmute(f.ptr) };
            Some(func())
        }
        "i64->i64" if !q.is_empty() => {
            let func: extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(f.ptr) };
            Some(func(q[0]))
        }
        "i64,i64->i64" if q.len() >= 2 => {
            let func: extern "C" fn(i64, i64) -> i64 = unsafe { std::mem::transmute(f.ptr) };
            Some(func(q[0], q[1]))
        }
        "f64->f64" if !q.is_empty() => {
            let a = f64::from_bits(q[0] as u64);
            let func: extern "C" fn(f64) -> f64 = unsafe { std::mem::transmute(f.ptr) };
            Some(func(a).to_bits() as i64)
        }
        "f64,f64->f64" if q.len() >= 2 => {
            let a = f64::from_bits(q[0] as u64);
            let b = f64::from_bits(q[1] as u64);
            let func: extern "C" fn(f64, f64) -> f64 = unsafe { std::mem::transmute(f.ptr) };
            Some(func(a, b).to_bits() as i64)
        }
        "str->i64" | "str->str" if !q.is_empty() => {
            let func: extern "C" fn(*const c_char) -> i64 = unsafe { std::mem::transmute(f.ptr) };
            Some(func(q[0] as *const c_char))
        }
        "i64,str->i64" if q.len() >= 2 => {
            let func: extern "C" fn(i64, *const c_char) -> i64 = unsafe { std::mem::transmute(f.ptr) };
            Some(func(q[0], q[1] as *const c_char))
        }
        _ => None,
    };
    if let Some(res_val) = ok {
        unsafe {
            *enum_ptr = 0;
            *enum_ptr.add(1) = res_val;
        }
    } else {
        unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = alloc_c_string("Unsupported FFI signature or missing args in AOT") as i64;
        }
    }
    enum_ptr as i64
}

fn result_to_enum_ptr(res: Result<i64, String>) -> i64 {
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    match res {
        Ok(v) => unsafe {
            *enum_ptr = 0;
            *enum_ptr.add(1) = v;
        },
        Err(e) => unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = alloc_c_string(&e) as i64;
        },
    }
    enum_ptr as i64
}

/// Computes SHA-256 hex digest of a NUL-terminated C string.
///
/// # Safety
/// `data` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_sha256(data: *const c_char) -> *const c_char {
    let bytes = if data.is_null() {
        &[][..]
    } else {
        unsafe { CStr::from_ptr(data) }.to_bytes()
    };
    alloc_c_string(&crypto::sha256_hex(bytes))
}

/// Computes HMAC-SHA256 hex digest.
///
/// # Safety
/// Both pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_hmac_sha256(key: *const c_char, data: *const c_char) -> *const c_char {
    let k = if key.is_null() { &[][..] } else { unsafe { CStr::from_ptr(key) }.to_bytes() };
    let d = if data.is_null() { &[][..] } else { unsafe { CStr::from_ptr(data) }.to_bytes() };
    alloc_c_string(&crypto::hmac_sha256_hex(k, d))
}

#[no_mangle]
pub extern "C" fn meridian_uuid_v4() -> *const c_char {
    alloc_c_string(&crypto::uuid_v4_string())
}

/// Performs an HTTP/HTTPS GET request (`--allow-net`), returning `Result<String, String>`.
///
/// # Safety
/// `url` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_http_get(url: *const c_char) -> i64 {
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_NET == 0 {
        eprintln!("PermissionDenied: 'http_get' requires --allow-net");
        std::process::abort();
    }
    let u = if url.is_null() { "" } else { unsafe { CStr::from_ptr(url) }.to_str().unwrap_or("") };
    result_to_enum_ptr(net_db::http_request("GET", u, None).map(|s| alloc_c_string(&s) as i64))
}

/// Performs an HTTP/HTTPS POST request (`--allow-net`), returning `Result<String, String>`.
///
/// # Safety
/// All pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_http_post(
    url: *const c_char,
    body: *const c_char,
    content_type: *const c_char,
) -> i64 {
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_NET == 0 {
        eprintln!("PermissionDenied: 'http_post' requires --allow-net");
        std::process::abort();
    }
    let u = if url.is_null() { "" } else { unsafe { CStr::from_ptr(url) }.to_str().unwrap_or("") };
    let b = if body.is_null() { "" } else { unsafe { CStr::from_ptr(body) }.to_str().unwrap_or("") };
    let ct = if content_type.is_null() {
        "application/json"
    } else {
        unsafe { CStr::from_ptr(content_type) }.to_str().unwrap_or("application/json")
    };
    result_to_enum_ptr(net_db::http_request("POST", u, Some((b, ct))).map(|s| alloc_c_string(&s) as i64))
}

/// Opens a SQLite database (`--allow-fs`), returning `Result<Int, String>`.
///
/// # Safety
/// `path` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_sqlite_open(path: *const c_char) -> i64 {
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_FS == 0 {
        eprintln!("PermissionDenied: 'sqlite_open' requires --allow-fs");
        std::process::abort();
    }
    let p = if path.is_null() { ":memory:" } else { unsafe { CStr::from_ptr(path) }.to_str().unwrap_or(":memory:") };
    result_to_enum_ptr(net_db::sqlite_open(p))
}

/// Executes a SQLite statement (`--allow-fs`), returning `Result<Int, String>`.
///
/// # Safety
/// `sql` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_sqlite_exec(db: i64, sql: *const c_char) -> i64 {
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_FS == 0 {
        eprintln!("PermissionDenied: 'sqlite_exec' requires --allow-fs");
        std::process::abort();
    }
    let s = if sql.is_null() { "" } else { unsafe { CStr::from_ptr(sql) }.to_str().unwrap_or("") };
    result_to_enum_ptr(net_db::sqlite_exec(db, s))
}

/// Queries SQLite rows as a JSON string (`--allow-fs`), returning `Result<String, String>`.
///
/// # Safety
/// `sql` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_sqlite_query(db: i64, sql: *const c_char) -> i64 {
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_FS == 0 {
        eprintln!("PermissionDenied: 'sqlite_query' requires --allow-fs");
        std::process::abort();
    }
    let s = if sql.is_null() { "" } else { unsafe { CStr::from_ptr(sql) }.to_str().unwrap_or("") };
    result_to_enum_ptr(net_db::sqlite_query(db, s).map(|rows| alloc_c_string(&rows) as i64))
}

static THREAD_HANDLES: OnceLock<Mutex<HashMap<i64, std::thread::JoinHandle<i64>>>> = OnceLock::new();
static NEXT_THREAD_ID: AtomicI64 = AtomicI64::new(1);

struct AotChannel {
    tx: Mutex<std::sync::mpsc::Sender<i64>>,
    rx: Mutex<std::sync::mpsc::Receiver<i64>>,
}

static CHANNELS: OnceLock<Mutex<HashMap<i64, std::sync::Arc<AotChannel>>>> = OnceLock::new();
static NEXT_CHANNEL_ID: AtomicI64 = AtomicI64::new(1);

/// Spawns a native OS thread executing a zero-argument Meridian closure (`fn() -> Int`).
///
/// # Safety
/// `closure_ptr` must be a valid heap-allocated closure (`[fn_ptr, captures...]`).
#[no_mangle]
pub unsafe extern "C" fn meridian_spawn_thread(closure_ptr: i64) -> i64 {
    if closure_ptr == 0 {
        return 0;
    }
    let handle = std::thread::spawn(move || {
        let fn_addr = unsafe { *(closure_ptr as *const usize) };
        let func: extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(fn_addr) };
        func(closure_ptr)
    });
    let id = NEXT_THREAD_ID.fetch_add(1, Ordering::Relaxed);
    let map = THREAD_HANDLES.get_or_init(|| Mutex::new(HashMap::new()));
    map.lock().unwrap().insert(id, handle);
    id
}

/// Joins a spawned OS thread and returns its `Int` result.
#[no_mangle]
pub extern "C" fn meridian_thread_join(handle_id: i64) -> i64 {
    let map = THREAD_HANDLES.get_or_init(|| Mutex::new(HashMap::new()));
    let handle = map.lock().unwrap().remove(&handle_id);
    match handle {
        Some(h) => h.join().unwrap_or(0),
        None => 0,
    }
}

/// Creates a new thread-safe MPSC channel and returns its handle `Int`.
#[no_mangle]
pub extern "C" fn meridian_channel_new() -> i64 {
    let (tx, rx) = std::sync::mpsc::channel::<i64>();
    let ch = std::sync::Arc::new(AotChannel {
        tx: Mutex::new(tx),
        rx: Mutex::new(rx),
    });
    let id = NEXT_CHANNEL_ID.fetch_add(1, Ordering::Relaxed);
    let map = CHANNELS.get_or_init(|| Mutex::new(HashMap::new()));
    map.lock().unwrap().insert(id, ch);
    id
}

/// Sends an `Int` value on a channel.
#[no_mangle]
pub extern "C" fn meridian_channel_send(ch_id: i64, val: i64) -> i64 {
    let map = CHANNELS.get_or_init(|| Mutex::new(HashMap::new()));
    let ch = map.lock().unwrap().get(&ch_id).cloned();
    if let Some(c) = ch {
        let _ = c.tx.lock().unwrap().send(val);
    }
    0
}

/// Receives an `Int` value from a channel, blocking until available.
#[no_mangle]
pub extern "C" fn meridian_channel_recv(ch_id: i64) -> i64 {
    let map = CHANNELS.get_or_init(|| Mutex::new(HashMap::new()));
    let ch = map.lock().unwrap().get(&ch_id).cloned();
    if let Some(c) = ch {
        c.rx.lock().unwrap().recv().unwrap_or(0)
    } else {
        0
    }
}

/// Evaluates a Python expression via `libpython` FFI (`--allow-ffi`), returning `Result<String, String>`.
///
/// # Safety
/// `expr` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_py_eval(expr: *const c_char) -> i64 {
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_FFI == 0 {
        eprintln!("PermissionDenied: 'py_eval' requires --allow-ffi");
        std::process::abort();
    }
    let e = if expr.is_null() { "" } else { unsafe { CStr::from_ptr(expr) }.to_str().unwrap_or("") };
    result_to_enum_ptr(py_bridge::py_eval(e).map(|s| alloc_c_string(&s) as i64))
}

/// Calls `module.func(arg)` via `libpython` FFI (`--allow-ffi`), returning `Result<String, String>`.
///
/// # Safety
/// All pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_py_call(
    module: *const c_char,
    func: *const c_char,
    arg: *const c_char,
) -> i64 {
    if AOT_CAPS.load(Ordering::Relaxed) & CAP_FFI == 0 {
        eprintln!("PermissionDenied: 'py_call' requires --allow-ffi");
        std::process::abort();
    }
    let m = if module.is_null() { "" } else { unsafe { CStr::from_ptr(module) }.to_str().unwrap_or("") };
    let f = if func.is_null() { "" } else { unsafe { CStr::from_ptr(func) }.to_str().unwrap_or("") };
    let a = if arg.is_null() { "" } else { unsafe { CStr::from_ptr(arg) }.to_str().unwrap_or("") };
    result_to_enum_ptr(py_bridge::py_call(m, f, a).map(|s| alloc_c_string(&s) as i64))
}

/// Returns `1` if `pattern` matches anywhere in `text`, else `0`.
///
/// # Safety
/// Both pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_regex_match(pattern: *const c_char, text: *const c_char) -> i64 {
    let p = if pattern.is_null() { "" } else { unsafe { CStr::from_ptr(pattern) }.to_str().unwrap_or("") };
    let t = if text.is_null() { "" } else { unsafe { CStr::from_ptr(text) }.to_str().unwrap_or("") };
    i64::from(regex_lite::regex_match(p, t))
}

/// Finds the first match of `pattern` in `text`, returning `Option<String>`.
///
/// # Safety
/// Both pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_regex_find(pattern: *const c_char, text: *const c_char) -> i64 {
    let p = if pattern.is_null() { "" } else { unsafe { CStr::from_ptr(pattern) }.to_str().unwrap_or("") };
    let t = if text.is_null() { "" } else { unsafe { CStr::from_ptr(text) }.to_str().unwrap_or("") };
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    match regex_lite::regex_find(p, t) {
        Some(m) => unsafe {
            *enum_ptr = 0;
            *enum_ptr.add(1) = alloc_c_string(&m) as i64;
        },
        None => unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = 0;
        },
    }
    enum_ptr as i64
}

/// Replaces all matches of `pattern` in `text` with `replacement`.
///
/// # Safety
/// All pointers must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_regex_replace(
    pattern: *const c_char,
    text: *const c_char,
    replacement: *const c_char,
) -> *const c_char {
    let p = if pattern.is_null() { "" } else { unsafe { CStr::from_ptr(pattern) }.to_str().unwrap_or("") };
    let t = if text.is_null() { "" } else { unsafe { CStr::from_ptr(text) }.to_str().unwrap_or("") };
    let r = if replacement.is_null() { "" } else { unsafe { CStr::from_ptr(replacement) }.to_str().unwrap_or("") };
    alloc_c_string(&regex_lite::regex_replace(p, t, r))
}

/// Formats UTC epoch milliseconds with timezone `offset_minutes` as ISO-8601.
#[no_mangle]
pub extern "C" fn meridian_time_format_iso(epoch_ms: i64, offset_minutes: i64) -> *const c_char {
    alloc_c_string(&time_ext::time_format_iso(epoch_ms, offset_minutes))
}

/// Parses an ISO-8601 timestamp into UTC epoch milliseconds (`Result<Int, String>`).
///
/// # Safety
/// `iso` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_time_parse_iso(iso: *const c_char) -> i64 {
    let s = if iso.is_null() { "" } else { unsafe { CStr::from_ptr(iso) }.to_str().unwrap_or("") };
    result_to_enum_ptr(time_ext::time_parse_iso(s))
}

/// Adds `days` to `epoch_ms`.
#[no_mangle]
pub extern "C" fn meridian_time_add_days(epoch_ms: i64, days: i64) -> i64 {
    epoch_ms.saturating_add(days.saturating_mul(86_400_000))
}

/// Returns `a_ms - b_ms`.
#[no_mangle]
pub extern "C" fn meridian_time_diff_ms(a_ms: i64, b_ms: i64) -> i64 {
    a_ms.saturating_sub(b_ms)
}

#[no_mangle]
pub extern "C" fn meridian_div_by_zero() -> ! {
    eprintln!("RuntimeError: Division by zero");
    std::process::exit(1);
}

/// Prints an AOT `Option` (`{ tag, val }`).
///
/// # Safety
/// `ptr` must be null or a valid pointer to an AOT `Option` enum.
#[no_mangle]
pub unsafe extern "C" fn meridian_print_option(ptr: i64) {
    if ptr == 0 {
        println!("None");
        return;
    }
    let tag = unsafe { *(ptr as *const i64) };
    let val = unsafe { *((ptr as *const i64).add(1)) };
    if tag == 0 {
        println!("Some({})", val);
    } else {
        println!("None");
    }
}

/// Prints an AOT `Result` (`{ tag, val }`).
///
/// # Safety
/// `ptr` must be null or a valid pointer to an AOT `Result` enum.
#[no_mangle]
pub unsafe extern "C" fn meridian_print_result(ptr: i64) {
    if ptr == 0 {
        println!("Err(null)");
        return;
    }
    let tag = unsafe { *(ptr as *const i64) };
    let val = unsafe { *((ptr as *const i64).add(1)) };
    if tag == 0 {
        println!("Ok({})", val);
    } else {
        let msg = if val != 0 && (val as usize) > 0x10000 {
            unsafe { CStr::from_ptr(val as *const c_char) }.to_str().unwrap_or("err")
        } else {
            "err"
        };
        println!("Err({})", msg);
    }
}

#[no_mangle]
pub extern "C" fn meridian_math_sqrt(bits: i64) -> i64 {
    f64::from_bits(bits as u64).sqrt().to_bits() as i64
}

#[no_mangle]
pub extern "C" fn meridian_math_pow(base_bits: i64, exp_bits: i64) -> i64 {
    f64::from_bits(base_bits as u64)
        .powf(f64::from_bits(exp_bits as u64))
        .to_bits() as i64
}

#[no_mangle]
pub extern "C" fn meridian_math_floor(bits: i64) -> i64 {
    f64::from_bits(bits as u64).floor().to_bits() as i64
}

#[no_mangle]
pub extern "C" fn meridian_math_ceil(bits: i64) -> i64 {
    f64::from_bits(bits as u64).ceil().to_bits() as i64
}

#[no_mangle]
pub extern "C" fn meridian_hashset_new() -> i64 {
    let boxed = Box::new(std::collections::HashSet::<String>::new());
    Box::into_raw(boxed) as i64
}

/// Inserts a string into an AOT HashSet.
///
/// # Safety
/// `set_ptr` must be from `meridian_hashset_new`; `val` must be a valid C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_hashset_insert(set_ptr: i64, val: *const c_char) -> i64 {
    if set_ptr == 0 || val.is_null() {
        return 0;
    }
    let hs = unsafe { &mut *(set_ptr as *mut std::collections::HashSet<String>) };
    let s = unsafe { CStr::from_ptr(val) }.to_str().unwrap_or("").to_string();
    i64::from(hs.insert(s))
}

/// Checks if a string is in an AOT HashSet.
///
/// # Safety
/// `set_ptr` must be from `meridian_hashset_new`; `val` must be a valid C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_hashset_contains(set_ptr: i64, val: *const c_char) -> i64 {
    if set_ptr == 0 || val.is_null() {
        return 0;
    }
    let hs = unsafe { &*(set_ptr as *const std::collections::HashSet<String>) };
    let s = unsafe { CStr::from_ptr(val) }.to_str().unwrap_or("");
    i64::from(hs.contains(s))
}

fn alloc_aot_array_from_i64(items: &[i64]) -> i64 {
    let cap = items.len().max(4);
    let data = unsafe { meridian_alloc(cap * 8) } as *mut i64;
    for (i, v) in items.iter().enumerate() {
        unsafe { *data.add(i) = *v };
    }
    let header = unsafe { meridian_alloc(24) } as *mut i64;
    unsafe {
        *header = data as i64;
        *header.add(1) = items.len() as i64;
        *header.add(2) = cap as i64;
    }
    header as i64
}

/// Splits `s` by `sep` and returns an AOT array of C strings.
///
/// # Safety
/// `s` and `sep` must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_split(s: *const c_char, sep: *const c_char) -> i64 {
    let text = if s.is_null() { "" } else { unsafe { CStr::from_ptr(s) }.to_str().unwrap_or("") };
    let delim = if sep.is_null() { "" } else { unsafe { CStr::from_ptr(sep) }.to_str().unwrap_or("") };
    let ptrs: Vec<i64> = text.split(delim).map(|part| alloc_c_string(part) as i64).collect();
    alloc_aot_array_from_i64(&ptrs)
}

/// Returns substring `[start..end)` of `s`.
///
/// # Safety
/// `s` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_string_substring(s: *const c_char, start: i64, end: i64) -> *const c_char {
    let text = if s.is_null() { "" } else { unsafe { CStr::from_ptr(s) }.to_str().unwrap_or("") };
    let chars: Vec<char> = text.chars().collect();
    let s_idx = (start.max(0) as usize).min(chars.len());
    let e_idx = (end.max(0) as usize).min(chars.len());
    if s_idx >= e_idx {
        return alloc_c_string("");
    }
    let sub: String = chars[s_idx..e_idx].iter().collect();
    alloc_c_string(&sub)
}

fn skip_json_ws(bytes: &[u8], pos: &mut usize) {
    while *pos < bytes.len() && matches!(bytes[*pos], b' ' | b'\t' | b'\r' | b'\n') {
        *pos += 1;
    }
}

fn parse_json_str(bytes: &[u8], pos: &mut usize) -> Result<String, String> {
    if bytes.get(*pos) != Some(&b'"') {
        return Err("Expected '\"'".to_string());
    }
    *pos += 1;
    let mut out = String::new();
    while *pos < bytes.len() {
        let b = bytes[*pos];
        *pos += 1;
        match b {
            b'"' => return Ok(out),
            b'\\' => {
                let esc = *bytes.get(*pos).ok_or_else(|| "Unterminated escape".to_string())?;
                *pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    other => out.push(other as char),
                }
            }
            other => out.push(other as char),
        }
    }
    Err("Unterminated string".to_string())
}

fn parse_json_value(bytes: &[u8], pos: &mut usize) -> Result<i64, String> {
    skip_json_ws(bytes, pos);
    let b = *bytes.get(*pos).ok_or_else(|| "Unexpected end of JSON".to_string())?;
    match b {
        b'{' => {
            *pos += 1;
            let map_ptr = meridian_hashmap_new();
            let hm = unsafe { &mut *(map_ptr as *mut AotHashMap) };
            skip_json_ws(bytes, pos);
            if bytes.get(*pos) == Some(&b'}') {
                *pos += 1;
                return Ok(map_ptr);
            }
            loop {
                skip_json_ws(bytes, pos);
                let key = parse_json_str(bytes, pos)?;
                skip_json_ws(bytes, pos);
                if bytes.get(*pos) != Some(&b':') {
                    return Err("Expected ':' after object key".to_string());
                }
                *pos += 1;
                skip_json_ws(bytes, pos);
                let val_start = *pos;
                if bytes.get(*pos) == Some(&b'"') {
                    let s = parse_json_str(bytes, pos)?;
                    hm.map.insert(key, AotJsonValue::Str(s));
                } else {
                    let v_raw = parse_json_value(bytes, pos)?;
                    let slice = std::str::from_utf8(&bytes[val_start..*pos]).unwrap_or("").trim();
                    if slice.starts_with('{') {
                        hm.map.insert(key, AotJsonValue::Map(v_raw));
                    } else if slice.starts_with('[') {
                        hm.map.insert(key, AotJsonValue::Arr(v_raw));
                    } else if let Ok(n) = slice.parse::<i64>() {
                        hm.map.insert(key, AotJsonValue::Int(n));
                    } else if slice == "true" || slice == "false" || slice == "null" {
                        hm.map.insert(key, AotJsonValue::Str(slice.to_string()));
                    } else {
                        hm.map.insert(key, AotJsonValue::Int(v_raw));
                    }
                }
                skip_json_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(b',') => *pos += 1,
                    Some(b'}') => {
                        *pos += 1;
                        return Ok(map_ptr);
                    }
                    _ => return Err("Expected ',' or '}' in JSON object".to_string()),
                }
            }
        }
        b'[' => {
            *pos += 1;
            let mut elems = Vec::new();
            skip_json_ws(bytes, pos);
            if bytes.get(*pos) == Some(&b']') {
                *pos += 1;
                return Ok(alloc_aot_array_from_i64(&elems));
            }
            loop {
                elems.push(parse_json_value(bytes, pos)?);
                skip_json_ws(bytes, pos);
                match bytes.get(*pos) {
                    Some(b',') => *pos += 1,
                    Some(b']') => {
                        *pos += 1;
                        return Ok(alloc_aot_array_from_i64(&elems));
                    }
                    _ => return Err("Expected ',' or ']' in JSON array".to_string()),
                }
            }
        }
        b'"' => Ok(alloc_c_string(&parse_json_str(bytes, pos)?) as i64),
        b't' if bytes[*pos..].starts_with(b"true") => {
            *pos += 4;
            Ok(1)
        }
        b'f' if bytes[*pos..].starts_with(b"false") => {
            *pos += 5;
            Ok(0)
        }
        b'n' if bytes[*pos..].starts_with(b"null") => {
            *pos += 4;
            Ok(0)
        }
        b'-' | b'0'..=b'9' => {
            let start = *pos;
            while *pos < bytes.len()
                && matches!(bytes[*pos], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
            {
                *pos += 1;
            }
            let num_s = std::str::from_utf8(&bytes[start..*pos]).map_err(|_| "Invalid number".to_string())?;
            if let Ok(i) = num_s.parse::<i64>() {
                Ok(i)
            } else if let Ok(f) = num_s.parse::<f64>() {
                Ok(f.to_bits() as i64)
            } else {
                Err(format!("Invalid JSON number '{}'", num_s))
            }
        }
        _ => Err(format!("Unexpected character '{}' in JSON", b as char)),
    }
}

/// Parses any JSON value (objects, arrays, strings, numbers, bools, null recursively) into `Result`.
///
/// # Safety
/// `s` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_json_parse(s: *const c_char) -> i64 {
    let text = if s.is_null() { "" } else { unsafe { CStr::from_ptr(s) }.to_str().unwrap_or("") };
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    match parse_json_value(bytes, &mut pos) {
        Ok(val) => {
            skip_json_ws(bytes, &mut pos);
            if pos != bytes.len() {
                result_to_enum_ptr(Err("Trailing characters after JSON value".to_string()))
            } else {
                result_to_enum_ptr(Ok(val))
            }
        }
        Err(e) => result_to_enum_ptr(Err(e)),
    }
}

/// Reads a file to a string (`Result<String, String>`), gated by `CAP_FS`.
///
/// # Safety
/// `path` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_read_file(path: *const c_char) -> i64 {
    if !meridian_has_cap(CAP_FS) {
        return result_to_enum_ptr(Err("PermissionDenied: 'read_file' requires --allow-fs".to_string()));
    }
    let p = if path.is_null() { "" } else { unsafe { CStr::from_ptr(path) }.to_str().unwrap_or("") };
    result_to_enum_ptr(std::fs::read_to_string(p).map(|c| alloc_c_string(&c) as i64).map_err(|e| e.to_string()))
}

/// Writes `content` to `path` (`Result<Bool, String>`), gated by `CAP_FS`.
///
/// # Safety
/// `path` and `content` must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_file_write(path: *const c_char, content: *const c_char) -> i64 {
    if !meridian_has_cap(CAP_FS) {
        return result_to_enum_ptr(Err("PermissionDenied: 'file_write' requires --allow-fs".to_string()));
    }
    let p = if path.is_null() { "" } else { unsafe { CStr::from_ptr(path) }.to_str().unwrap_or("") };
    let c = if content.is_null() { "" } else { unsafe { CStr::from_ptr(content) }.to_str().unwrap_or("") };
    result_to_enum_ptr(std::fs::write(p, c).map(|_| 1).map_err(|e| e.to_string()))
}

/// Appends `content` to `path` (`Result<Bool, String>`), gated by `CAP_FS`.
///
/// # Safety
/// `path` and `content` must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_file_append(path: *const c_char, content: *const c_char) -> i64 {
    if !meridian_has_cap(CAP_FS) {
        return result_to_enum_ptr(Err("PermissionDenied: 'file_append' requires --allow-fs".to_string()));
    }
    use std::io::Write;
    let p = if path.is_null() { "" } else { unsafe { CStr::from_ptr(path) }.to_str().unwrap_or("") };
    let c = if content.is_null() { "" } else { unsafe { CStr::from_ptr(content) }.to_str().unwrap_or("") };
    let res = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(p)
        .and_then(|mut f| f.write_all(c.as_bytes()))
        .map(|_| 1)
        .map_err(|e| e.to_string());
    result_to_enum_ptr(res)
}

/// Deletes a file at `path` (`Result<Bool, String>`), gated by `CAP_FS`.
///
/// # Safety
/// `path` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_file_delete(path: *const c_char) -> i64 {
    if !meridian_has_cap(CAP_FS) {
        return result_to_enum_ptr(Err("PermissionDenied: 'file_delete' requires --allow-fs".to_string()));
    }
    let p = if path.is_null() { "" } else { unsafe { CStr::from_ptr(path) }.to_str().unwrap_or("") };
    result_to_enum_ptr(std::fs::remove_file(p).map(|_| 1).map_err(|e| e.to_string()))
}

/// Lists directory entries at `path` (`Result<Array<String>, String>`), gated by `CAP_FS`.
///
/// # Safety
/// `path` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_read_dir(path: *const c_char) -> i64 {
    if !meridian_has_cap(CAP_FS) {
        return result_to_enum_ptr(Err("PermissionDenied: 'read_dir' requires --allow-fs".to_string()));
    }
    let p = if path.is_null() { "." } else { unsafe { CStr::from_ptr(path) }.to_str().unwrap_or(".") };
    let res = std::fs::read_dir(p).map(|entries| {
        let mut ptrs = Vec::new();
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                ptrs.push(alloc_c_string(name) as i64);
            }
        }
        alloc_aot_array_from_i64(&ptrs)
    }).map_err(|e| e.to_string());
    result_to_enum_ptr(res)
}

/// Reads an environment variable (`Option<String>`).
///
/// # Safety
/// `name` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_env_var(name: *const c_char) -> i64 {
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    let key = if name.is_null() { "" } else { unsafe { CStr::from_ptr(name) }.to_str().unwrap_or("") };
    match std::env::var(key) {
        Ok(val) => unsafe {
            *enum_ptr = 0;
            *enum_ptr.add(1) = alloc_c_string(&val) as i64;
        },
        Err(_) => unsafe {
            *enum_ptr = 1;
            *enum_ptr.add(1) = 0;
        },
    }
    enum_ptr as i64
}

#[no_mangle]
pub extern "C" fn meridian_env_args() -> i64 {
    let ptrs: Vec<i64> = std::env::args().map(|a| alloc_c_string(&a) as i64).collect();
    alloc_aot_array_from_i64(&ptrs)
}

#[no_mangle]
pub extern "C" fn meridian_sleep_ms(ms: i64) -> i64 {
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms as u64));
    }
    0
}

/// Runs an external command with arguments (`Result<String, String>`), gated by `CAP_RUN`.
///
/// # Safety
/// `cmd` must be a valid C string; `args_arr` must be 0 or a valid AOT string array.
#[no_mangle]
pub unsafe extern "C" fn meridian_process_output(cmd: *const c_char, args_arr: i64) -> i64 {
    if !meridian_has_cap(CAP_RUN) {
        return result_to_enum_ptr(Err("PermissionDenied: 'process_output' requires --allow-run".to_string()));
    }
    let command = if cmd.is_null() { "" } else { unsafe { CStr::from_ptr(cmd) }.to_str().unwrap_or("") };
    let mut arg_list = Vec::new();
    if args_arr != 0 {
        let is_deque = vecdeque_registry()
            .lock()
            .map(|reg| reg.contains(&(args_arr as usize)))
            .unwrap_or(false);
        if is_deque {
            let dq = unsafe { &*(args_arr as *const std::collections::VecDeque<i64>) };
            for &item in dq.iter() {
                let s_ptr = item as *const c_char;
                if !s_ptr.is_null() {
                    if let Ok(s) = unsafe { CStr::from_ptr(s_ptr) }.to_str() {
                        arg_list.push(s.to_string());
                    }
                }
            }
        } else {
            let arr_ptr = args_arr as *const i64;
            let data_ptr = unsafe { *arr_ptr } as *const i64;
            let len = unsafe { *arr_ptr.add(1) };
            if !data_ptr.is_null() && len > 0 {
                for i in 0..len {
                    let s_ptr = unsafe { *data_ptr.add(i as usize) } as *const c_char;
                    if !s_ptr.is_null() {
                        if let Ok(s) = unsafe { CStr::from_ptr(s_ptr) }.to_str() {
                            arg_list.push(s.to_string());
                        }
                    }
                }
            }
        }
    }
    let res = std::process::Command::new(command)
        .args(&arg_list)
        .output()
        .map(|o| alloc_c_string(&String::from_utf8_lossy(&o.stdout)) as i64)
        .map_err(|e| e.to_string());
    result_to_enum_ptr(res)
}

/// Binds a TCP listener on `addr` (`Result<TcpListener, String>`), gated by `CAP_NET`.
///
/// # Safety
/// `addr` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_tcp_bind(addr: *const c_char) -> i64 {
    if !meridian_has_cap(CAP_NET) {
        return result_to_enum_ptr(Err("PermissionDenied: 'tcp_bind' requires --allow-net".to_string()));
    }
    let a = if addr.is_null() { "" } else { unsafe { CStr::from_ptr(addr) }.to_str().unwrap_or("") };
    let res = std::net::TcpListener::bind(a)
        .map(|l| Box::into_raw(Box::new(l)) as i64)
        .map_err(|e| e.to_string());
    result_to_enum_ptr(res)
}

/// Accepts a TCP connection (`Result<TcpStream, String>`), gated by `CAP_NET`.
///
/// # Safety
/// `listener_ptr` must be a valid handle returned by `meridian_tcp_bind`.
#[no_mangle]
pub unsafe extern "C" fn meridian_tcp_accept(listener_ptr: i64) -> i64 {
    if !meridian_has_cap(CAP_NET) {
        return result_to_enum_ptr(Err("PermissionDenied: 'tcp_accept' requires --allow-net".to_string()));
    }
    if listener_ptr == 0 {
        return result_to_enum_ptr(Err("Invalid TcpListener".to_string()));
    }
    let listener = unsafe { &*(listener_ptr as *const std::net::TcpListener) };
    let res = listener
        .accept()
        .map(|(stream, _)| Box::into_raw(Box::new(stream)) as i64)
        .map_err(|e| e.to_string());
    result_to_enum_ptr(res)
}

/// Reads up to 4096 bytes from a TCP stream (`Result<String, String>`), gated by `CAP_NET`.
///
/// # Safety
/// `stream_ptr` must be a valid handle returned by `meridian_tcp_accept`.
#[no_mangle]
pub unsafe extern "C" fn meridian_tcp_read(stream_ptr: i64) -> i64 {
    if !meridian_has_cap(CAP_NET) {
        return result_to_enum_ptr(Err("PermissionDenied: 'tcp_read' requires --allow-net".to_string()));
    }
    if stream_ptr == 0 {
        return result_to_enum_ptr(Err("Invalid TcpStream".to_string()));
    }
    use std::io::Read;
    let stream = unsafe { &mut *(stream_ptr as *mut std::net::TcpStream) };
    let mut buf = [0u8; 4096];
    let res = stream
        .read(&mut buf)
        .map(|n| alloc_c_string(&String::from_utf8_lossy(&buf[..n])) as i64)
        .map_err(|e| e.to_string());
    result_to_enum_ptr(res)
}

/// Writes `data` to a TCP stream (`Result<Bool, String>`), gated by `CAP_NET`.
///
/// # Safety
/// `stream_ptr` must be from `meridian_tcp_accept`; `data` must be a valid C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_tcp_write(stream_ptr: i64, data: *const c_char) -> i64 {
    if !meridian_has_cap(CAP_NET) {
        return result_to_enum_ptr(Err("PermissionDenied: 'tcp_write' requires --allow-net".to_string()));
    }
    if stream_ptr == 0 {
        return result_to_enum_ptr(Err("Invalid TcpStream".to_string()));
    }
    use std::io::Write;
    let stream = unsafe { &mut *(stream_ptr as *mut std::net::TcpStream) };
    let s = if data.is_null() { "" } else { unsafe { CStr::from_ptr(data) }.to_str().unwrap_or("") };
    let res = stream
        .write_all(s.as_bytes())
        .map(|_| 1)
        .map_err(|e| e.to_string());
    result_to_enum_ptr(res)
}

static WEAK_NEXT_ID: AtomicI64 = AtomicI64::new(1);
static WEAK_TABLE: OnceLock<Mutex<HashMap<i64, i64>>> = OnceLock::new();

fn weak_table() -> &'static Mutex<HashMap<i64, i64>> {
    WEAK_TABLE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Creates a weak handle pointing to `target_ptr` so cycles can be broken explicitly.
#[no_mangle]
pub extern "C" fn meridian_weak_new(target_ptr: i64) -> i64 {
    if target_ptr == 0 {
        return 0;
    }
    let id = WEAK_NEXT_ID.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut tbl) = weak_table().lock() {
        tbl.insert(id, target_ptr);
    }
    id
}

/// Upgrades a weak handle to `Option<T>` (`Some(ptr)` if still alive, `None` if cleared).
#[no_mangle]
pub extern "C" fn meridian_weak_upgrade(weak_id: i64) -> i64 {
    let enum_ptr = unsafe { meridian_alloc(16) } as *mut i64;
    let found = if weak_id == 0 {
        None
    } else {
        weak_table().lock().ok().and_then(|t| t.get(&weak_id).copied())
    };
    match found {
        Some(ptr) => unsafe {
            *enum_ptr = 0; // Some
            *enum_ptr.add(1) = ptr;
        },
        None => unsafe {
            *enum_ptr = 1; // None
            *enum_ptr.add(1) = 0;
        },
    }
    enum_ptr as i64
}

/// Clears a weak handle so future `weak_upgrade` calls return `None`.
#[no_mangle]
pub extern "C" fn meridian_weak_drop(weak_id: i64) -> i64 {
    if weak_id != 0 {
        if let Ok(mut tbl) = weak_table().lock() {
            tbl.remove(&weak_id);
        }
    }
    0
}

/// Returns the ARC reference count of a heap pointer allocated via `meridian_alloc` (0 if null).
///
/// # Safety
/// `ptr` must be 0 or a pointer returned by `meridian_alloc`.
#[no_mangle]
pub unsafe extern "C" fn meridian_arc_refcount(ptr: i64) -> i64 {
    if ptr == 0 {
        return 0;
    }
    unsafe { meridian_refcount(ptr as *const u8) as i64 }
}

/// Serves one HTTP/1.1 request on `addr`, returning `Result<String, String>` (request line).
///
/// # Safety
/// `addr` and `body` must be null or valid NUL-terminated C strings.
#[no_mangle]
pub unsafe extern "C" fn meridian_http_serve_once(
    addr: *const c_char,
    status: i64,
    body: *const c_char,
) -> i64 {
    if !meridian_has_cap(CAP_NET) {
        return result_to_enum_ptr(Err("PermissionDenied: 'http_serve_once' requires --allow-net".to_string()));
    }
    let a = if addr.is_null() { "" } else { unsafe { CStr::from_ptr(addr) }.to_str().unwrap_or("") };
    let b = if body.is_null() { "" } else { unsafe { CStr::from_ptr(body) }.to_str().unwrap_or("") };
    let res = net_v040::http_serve_once_impl(a, status, b).map(|r| alloc_c_string(&r) as i64);
    result_to_enum_ptr(res)
}

/// Computes RFC 6455 `Sec-WebSocket-Accept` from `client_key`.
///
/// # Safety
/// `client_key` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_ws_handshake(client_key: *const c_char) -> *const c_char {
    let k = if client_key.is_null() { "" } else { unsafe { CStr::from_ptr(client_key) }.to_str().unwrap_or("") };
    alloc_c_string(&net_v040::ws_handshake_impl(k))
}

/// Connects to a Redis RESP2 server at `addr`, returning `Result<Int, String>`.
///
/// # Safety
/// `addr` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_redis_connect(addr: *const c_char) -> i64 {
    if !meridian_has_cap(CAP_NET) {
        return result_to_enum_ptr(Err("PermissionDenied: 'redis_connect' requires --allow-net".to_string()));
    }
    let a = if addr.is_null() { "" } else { unsafe { CStr::from_ptr(addr) }.to_str().unwrap_or("") };
    result_to_enum_ptr(net_v040::redis_connect_impl(a))
}

/// Executes a RESP2 command on a Redis connection handle, returning `Result<String, String>`.
///
/// # Safety
/// `cmd` must be null or a valid NUL-terminated C string.
#[no_mangle]
pub unsafe extern "C" fn meridian_redis_cmd(conn: i64, cmd: *const c_char) -> i64 {
    if !meridian_has_cap(CAP_NET) {
        return result_to_enum_ptr(Err("PermissionDenied: 'redis_cmd' requires --allow-net".to_string()));
    }
    let c = if cmd.is_null() { "" } else { unsafe { CStr::from_ptr(cmd) }.to_str().unwrap_or("") };
    let res = net_v040::redis_cmd_impl(conn, c).map(|r| alloc_c_string(&r) as i64);
    result_to_enum_ptr(res)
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
