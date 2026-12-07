use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::sync::OnceLock;

#[cfg(unix)]
extern "C" {
    fn dlopen(filename: *const c_char, flag: i32) -> *mut u8;
    fn dlsym(handle: *mut u8, symbol: *const c_char) -> *mut u8;
}

#[cfg(windows)]
extern "system" {
    fn LoadLibraryA(lpLibFileName: *const c_char) -> *mut u8;
    fn GetProcAddress(hModule: *mut u8, lpProcName: *const c_char) -> *mut u8;
}

struct PyApi {
    py_initialize: unsafe extern "C" fn(),
    py_is_initialized: unsafe extern "C" fn() -> c_int,
    py_gil_ensure: unsafe extern "C" fn() -> c_int,
    py_gil_release: unsafe extern "C" fn(c_int),
    py_import_add_module: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    py_module_get_dict: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    py_run_string_flags: unsafe extern "C" fn(*const c_char, c_int, *mut c_void, *mut c_void, *mut c_void) -> *mut c_void,
    py_import_import_module: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    py_object_get_attr_string: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
    py_unicode_from_string: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    py_object_call_function_obj_args: unsafe extern "C" fn(*mut c_void, ...) -> *mut c_void,
    py_object_str: unsafe extern "C" fn(*mut c_void) -> *mut c_void,
    py_unicode_as_utf8: unsafe extern "C" fn(*mut c_void) -> *const c_char,
    py_decref: unsafe extern "C" fn(*mut c_void),
    py_err_occurred: unsafe extern "C" fn() -> *mut c_void,
    py_err_clear: unsafe extern "C" fn(),
}

// Safety: CPython API calls are serialized/protected via PyGILState_Ensure/Release.
unsafe impl Send for PyApi {}
unsafe impl Sync for PyApi {}

static PY_API: OnceLock<Result<PyApi, String>> = OnceLock::new();

fn open_lib(path: &CStr) -> *mut u8 {
    #[cfg(unix)]
    unsafe {
        dlopen(path.as_ptr(), 1)
    }
    #[cfg(windows)]
    unsafe {
        LoadLibraryA(path.as_ptr())
    }
    #[cfg(all(not(unix), not(windows)))]
    {
        let _ = path;
        std::ptr::null_mut()
    }
}

unsafe fn load_sym<T>(handle: *mut u8, name: &CStr) -> Result<T, String> {
    #[cfg(unix)]
    let p = dlsym(handle, name.as_ptr());
    #[cfg(windows)]
    let p = GetProcAddress(handle, name.as_ptr());
    #[cfg(all(not(unix), not(windows)))]
    let p: *mut u8 = std::ptr::null_mut();

    if p.is_null() {
        Err(format!("Missing Python C-API symbol: {}", name.to_string_lossy()))
    } else {
        Ok(std::mem::transmute_copy(&p))
    }
}

fn discover_python_dylib() -> Option<CString> {
    if let Ok(p) = std::env::var("MERIDIAN_PYTHON_LIB") {
        if let Ok(cs) = CString::new(p) {
            return Some(cs);
        }
    }
    let out = std::process::Command::new("python3")
        .args([
            "-c",
            "import sysconfig, sys, os, glob; d=sysconfig.get_config_var('LIBDIR') or ''; v=f'{sys.version_info[0]}.{sys.version_info[1]}'; cands=[os.path.join(d, f'libpython{v}.dylib'), os.path.join(d, f'libpython{v}.so'), os.path.join(d, sysconfig.get_config_var('INSTSONAME') or ''), os.path.join(d, sysconfig.get_config_var('LDLIBRARY') or '')]; cands += glob.glob(os.path.join(d, 'libpython3*.dylib')) + glob.glob(os.path.join(d, 'libpython3*.so*')); print(next((p for p in cands if p and os.path.isfile(p) and not p.endswith('.a')), ''))",
        ])
        .output()
        .ok()?;
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() {
        None
    } else {
        CString::new(path).ok()
    }
}

fn get_py() -> Result<&'static PyApi, String> {
    let res = PY_API.get_or_init(|| {
        let mut handle = std::ptr::null_mut();
        if let Some(discovered) = discover_python_dylib() {
            handle = open_lib(&discovered);
        }
        if handle.is_null() {
            let candidates: &[&CStr] = &[
                c"libpython3.13.dylib",
                c"libpython3.12.dylib",
                c"libpython3.11.dylib",
                c"libpython3.10.dylib",
                c"libpython3.dylib",
                c"libpython3.12.so",
                c"libpython3.11.so",
                c"libpython3.10.so",
                c"libpython3.so",
                c"python312.dll",
                c"python311.dll",
                c"python3.dll",
            ];
            for &c in candidates {
                handle = open_lib(c);
                if !handle.is_null() {
                    break;
                }
            }
        }
        if handle.is_null() {
            return Err("libpython shared library not found (set MERIDIAN_PYTHON_LIB or install python3)".to_string());
        }

        unsafe {
            let api = PyApi {
                py_initialize: load_sym(handle, c"Py_Initialize")?,
                py_is_initialized: load_sym(handle, c"Py_IsInitialized")?,
                py_gil_ensure: load_sym(handle, c"PyGILState_Ensure")?,
                py_gil_release: load_sym(handle, c"PyGILState_Release")?,
                py_import_add_module: load_sym(handle, c"PyImport_AddModule")?,
                py_module_get_dict: load_sym(handle, c"PyModule_GetDict")?,
                py_run_string_flags: load_sym(handle, c"PyRun_StringFlags")?,
                py_import_import_module: load_sym(handle, c"PyImport_ImportModule")?,
                py_object_get_attr_string: load_sym(handle, c"PyObject_GetAttrString")?,
                py_unicode_from_string: load_sym(handle, c"PyUnicode_FromString")?,
                py_object_call_function_obj_args: load_sym(handle, c"PyObject_CallFunctionObjArgs")?,
                py_object_str: load_sym(handle, c"PyObject_Str")?,
                py_unicode_as_utf8: load_sym(handle, c"PyUnicode_AsUTF8")?,
                py_decref: load_sym(handle, c"Py_DecRef")?,
                py_err_occurred: load_sym(handle, c"PyErr_Occurred")?,
                py_err_clear: load_sym(handle, c"PyErr_Clear")?,
            };
            if (api.py_is_initialized)() == 0 {
                (api.py_initialize)();
            }
            Ok(api)
        }
    });
    res.as_ref().map_err(|e| e.clone())
}

unsafe fn py_obj_to_string(api: &PyApi, obj: *mut c_void) -> Result<String, String> {
    if obj.is_null() {
        if !(api.py_err_occurred)().is_null() {
            (api.py_err_clear)();
        }
        return Err("Python exception occurred".to_string());
    }
    let str_obj = (api.py_object_str)(obj);
    if str_obj.is_null() {
        (api.py_decref)(obj);
        if !(api.py_err_occurred)().is_null() {
            (api.py_err_clear)();
        }
        return Err("Failed to convert Python object to str".to_string());
    }
    let utf8_ptr = (api.py_unicode_as_utf8)(str_obj);
    let out = if utf8_ptr.is_null() {
        String::new()
    } else {
        CStr::from_ptr(utf8_ptr).to_string_lossy().into_owned()
    };
    (api.py_decref)(str_obj);
    (api.py_decref)(obj);
    Ok(out)
}

/// Evaluates a Python expression in `__main__` via `libpython` FFI and returns `str(result)`.
pub fn py_eval(expr: &str) -> Result<String, String> {
    let api = get_py()?;
    let c_expr = CString::new(expr).map_err(|_| "Interior NUL in Python expression".to_string())?;
    unsafe {
        let gil = (api.py_gil_ensure)();
        let main_mod = (api.py_import_add_module)(c"__main__".as_ptr());
        if main_mod.is_null() {
            (api.py_gil_release)(gil);
            return Err("Failed to get __main__ module".to_string());
        }
        let globals = (api.py_module_get_dict)(main_mod);
        // Py_eval_input = 258
        let res = (api.py_run_string_flags)(c_expr.as_ptr(), 258, globals, globals, std::ptr::null_mut());
        let out = py_obj_to_string(api, res);
        (api.py_gil_release)(gil);
        out
    }
}

/// Imports a Python module, calls `module.func(arg)` via `libpython` FFI, and returns `str(result)`.
pub fn py_call(module_name: &str, func_name: &str, arg: &str) -> Result<String, String> {
    let api = get_py()?;
    let c_mod = CString::new(module_name).map_err(|_| "Invalid module name".to_string())?;
    let c_fn = CString::new(func_name).map_err(|_| "Invalid function name".to_string())?;
    let c_arg = CString::new(arg).map_err(|_| "Invalid arg".to_string())?;

    unsafe {
        let gil = (api.py_gil_ensure)();
        let module = (api.py_import_import_module)(c_mod.as_ptr());
        if module.is_null() {
            if !(api.py_err_occurred)().is_null() {
                (api.py_err_clear)();
            }
            (api.py_gil_release)(gil);
            return Err(format!("Failed to import Python module '{}'", module_name));
        }
        let func = (api.py_object_get_attr_string)(module, c_fn.as_ptr());
        if func.is_null() {
            (api.py_decref)(module);
            if !(api.py_err_occurred)().is_null() {
                (api.py_err_clear)();
            }
            (api.py_gil_release)(gil);
            return Err(format!("Python function '{}.{}' not found", module_name, func_name));
        }
        let py_arg = (api.py_unicode_from_string)(c_arg.as_ptr());
        let res = (api.py_object_call_function_obj_args)(func, py_arg, std::ptr::null_mut::<c_void>());
        (api.py_decref)(py_arg);
        (api.py_decref)(func);
        (api.py_decref)(module);
        let out = py_obj_to_string(api, res);
        (api.py_gil_release)(gil);
        out
    }
}
