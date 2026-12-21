#![allow(clippy::needless_return)]
use meridian_vm::{Value, VM};
use std::fs;

#[derive(Debug, Clone, Copy, Default)]
pub struct RuntimeCapabilities {
    pub allow_fs: bool,
    pub allow_net: bool,
    pub allow_run: bool,
    pub allow_ffi: bool,
}

impl RuntimeCapabilities {
    pub fn allow_all() -> Self {
        Self {
            allow_fs: true,
            allow_net: true,
            allow_run: true,
            allow_ffi: true,
        }
    }
}

pub fn register_all(vm: &mut VM) {
    register_with_capabilities(vm, RuntimeCapabilities::allow_all());
}

pub fn register_with_capabilities(vm: &mut VM, caps: RuntimeCapabilities) {
    vm.register_native_function(
        "read_file",
        Box::new(move |args: &[Value]| {
            if !caps.allow_fs {
                return Value::Error("PermissionDenied: 'read_file' requires --allow-fs".to_string());
            }
            if args.len() != 1 {
                return Value::Error("read_file expects exactly 1 argument".to_string());
            }
            if let Value::String(path) = &args[0] {
                match fs::read_to_string(path) {
                    Ok(content) => Value::Enum(0, vec![Value::String(content)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e.to_string())]),
                }
            } else {
                Value::Error("read_file expects a String argument".to_string())
            }
        }),
    );

    // assert
    vm.register_native_function(
        "assert",
        Box::new(|args: &[Value]| {
            if args.is_empty() {
                return Value::Error("assert expects 1 argument".to_string());
            }
            if let Value::Bool(b) = args[0] {
                if b {
                    Value::Null
                } else {
                    Value::Error("Assertion failed".to_string())
                }
            } else {
                Value::Error("assert expects a boolean argument".to_string())
            }
        }),
    );

    // hashmap_new
    vm.register_native_function(
        "hashmap_new",
        Box::new(|args: &[Value]| {
            if !args.is_empty() {
                return Value::Error("hashmap_new expects 0 arguments".to_string());
            }
            let map: std::collections::HashMap<String, Value> = std::collections::HashMap::new();
            Value::NativeObject("HashMap".to_string(), std::sync::Arc::new(std::sync::Mutex::new(map)))
        }),
    );

    let hm_insert_impl = |args: &[Value]| -> Value {
        if args.len() != 3 {
            return Value::Error("hashmap_insert expects 3 arguments (map, key, value)".to_string());
        }
        if let Value::NativeObject(_, obj) = &args[0] {
            if let Value::String(key) = &args[1] {
                let mut guard = obj.lock().unwrap();
                if let Some(map) = guard.downcast_mut::<std::collections::HashMap<String, Value>>() {
                    map.insert(key.clone(), args[2].clone());
                    return Value::Null;
                }
            }
        }
        Value::Error("Invalid arguments to hashmap_insert".to_string())
    };
    vm.register_native_function("hashmap_insert", Box::new(hm_insert_impl));
    vm.register_native_function("hashmap_insert_str", Box::new(hm_insert_impl));
    vm.register_native_function("hashmap_insert_int", Box::new(hm_insert_impl));

    vm.register_native_function(
        "hashmap_get",
        Box::new(|args: &[Value]| {
            if args.len() != 2 {
                return Value::Error("hashmap_get expects 2 arguments (map, key)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                if let Value::String(key) = &args[1] {
                    let guard = obj.lock().unwrap();
                    if let Some(map) = guard.downcast_ref::<std::collections::HashMap<String, Value>>() {
                        if let Some(val) = map.get(key) {
                            return Value::Enum(0, vec![val.clone()]);
                        } else {
                            return Value::Enum(1, vec![]);
                        }
                    }
                }
            }
            return Value::Error("Invalid arguments to hashmap_get".to_string());
        }),
    );

    // HashSet
    vm.register_native_function(
        "hashset_new",
        Box::new(|args: &[Value]| {
            if !args.is_empty() {
                return Value::Error("hashset_new expects 0 arguments".to_string());
            }
            let set: std::collections::HashSet<String> = std::collections::HashSet::new();
            Value::NativeObject("HashSet".to_string(), std::sync::Arc::new(std::sync::Mutex::new(set)))
        }),
    );

    vm.register_native_function(
        "hashset_insert",
        Box::new(|args: &[Value]| {
            if args.len() != 2 {
                return Value::Error("hashset_insert expects 2 arguments (set, value)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                if let Value::String(val) = &args[1] {
                    let mut guard = obj.lock().unwrap();
                    if let Some(set) = guard.downcast_mut::<std::collections::HashSet<String>>() {
                        set.insert(val.clone());
                        return Value::Null;
                    }
                }
            }
            return Value::Error("Invalid arguments to hashset_insert".to_string());
        }),
    );

    vm.register_native_function(
        "hashset_contains",
        Box::new(|args: &[Value]| {
            if args.len() != 2 {
                return Value::Error("hashset_contains expects 2 arguments (set, value)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                if let Value::String(val) = &args[1] {
                    let guard = obj.lock().unwrap();
                    if let Some(set) = guard.downcast_ref::<std::collections::HashSet<String>>() {
                        return Value::Bool(set.contains(val));
                    }
                }
            }
            return Value::Error("Invalid arguments to hashset_contains".to_string());
        }),
    );

    // VecDeque
    vm.register_native_function(
        "vecdeque_new",
        Box::new(|args: &[Value]| {
            if !args.is_empty() {
                return Value::Error("vecdeque_new expects 0 arguments".to_string());
            }
            let deque: std::collections::VecDeque<Value> = std::collections::VecDeque::new();
            Value::NativeObject("VecDeque".to_string(), std::sync::Arc::new(std::sync::Mutex::new(deque)))
        }),
    );

    vm.register_native_function(
        "vecdeque_push_back",
        Box::new(|args: &[Value]| {
            if args.len() != 2 {
                return Value::Error("vecdeque_push_back expects 2 arguments (deque, value)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                let mut guard = obj.lock().unwrap();
                if let Some(deque) = guard.downcast_mut::<std::collections::VecDeque<Value>>() {
                    deque.push_back(args[1].clone());
                    return Value::Null;
                }
            }
            return Value::Error("Invalid arguments to vecdeque_push_back".to_string());
        }),
    );

    vm.register_native_function(
        "vecdeque_pop_front",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("vecdeque_pop_front expects 1 argument (deque)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                let mut guard = obj.lock().unwrap();
                if let Some(deque) = guard.downcast_mut::<std::collections::VecDeque<Value>>() {
                    if let Some(val) = deque.pop_front() {
                        return Value::Enum(0, vec![val]);
                    } else {
                        return Value::Enum(1, vec![]);
                    }
                }
            }
            return Value::Error("Invalid arguments to vecdeque_pop_front".to_string());
        }),
    );

    // JSON
    fn json_to_value(v: serde_json::Value) -> Value {
        match v {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(b) => Value::Bool(b),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    Value::Int(i)
                } else {
                    Value::Number(n.as_f64().unwrap_or(0.0))
                }
            }
            serde_json::Value::String(s) => Value::String(s),
            serde_json::Value::Array(arr) => Value::Array(std::sync::Arc::new(
                std::sync::Mutex::new(arr.into_iter().map(json_to_value).collect()),
            )),
            serde_json::Value::Object(obj) => {
                let mut map: std::collections::HashMap<String, Value> =
                    std::collections::HashMap::with_capacity(obj.len());
                for (k, val) in obj {
                    map.insert(k, json_to_value(val));
                }
                Value::NativeObject(
                    "HashMap".to_string(),
                    std::sync::Arc::new(std::sync::Mutex::new(map)),
                )
            }
        }
    }

    vm.register_native_function(
        "json_parse",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("json_parse expects 1 argument (json_string)".to_string());
            }
            if let Value::String(s) = &args[0] {
                let parsed: Result<serde_json::Value, _> = serde_json::from_str(s);
                match parsed {
                    Ok(val) => Value::Enum(0, vec![json_to_value(val)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e.to_string())]),
                }
            } else {
                Value::Error("json_parse expects a string".to_string())
            }
        }),
    );

    // Weak cycle-breaking references & ARC diagnostics (VM parity with AOT)
    use std::sync::atomic::{AtomicI64, Ordering};
    let weak_next = std::sync::Arc::new(AtomicI64::new(1));
    let weak_store: std::sync::Arc<std::sync::Mutex<std::collections::HashMap<i64, Value>>> =
        std::sync::Arc::new(std::sync::Mutex::new(std::collections::HashMap::new()));
    let weak_next_new = weak_next.clone();
    let weak_store_new = weak_store.clone();
    vm.register_native_function(
        "weak_new",
        Box::new(move |args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("weak_new expects 1 argument".to_string());
            }
            let id = weak_next_new.fetch_add(1, Ordering::Relaxed);
            weak_store_new.lock().unwrap().insert(id, args[0].clone());
            Value::Int(id)
        }),
    );
    let weak_store_up = weak_store.clone();
    vm.register_native_function(
        "weak_upgrade",
        Box::new(move |args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("weak_upgrade expects 1 argument (weak_id)".to_string());
            }
            if let Value::Int(id) = args[0] {
                match weak_store_up.lock().unwrap().get(&id).cloned() {
                    Some(v) => Value::Enum(0, vec![v]),
                    None => Value::Enum(1, vec![]),
                }
            } else {
                Value::Enum(1, vec![])
            }
        }),
    );
    vm.register_native_function(
        "weak_drop",
        Box::new(move |args: &[Value]| {
            if let Some(Value::Int(id)) = args.first() {
                weak_store.lock().unwrap().remove(id);
            }
            Value::Int(0)
        }),
    );
    vm.register_native_function(
        "arc_refcount",
        Box::new(|args: &[Value]| match args.first() {
            Some(Value::Array(a)) => Value::Int(std::sync::Arc::strong_count(a) as i64),
            Some(Value::NativeObject(_, o)) => Value::Int(std::sync::Arc::strong_count(o) as i64),
            Some(Value::Struct(_, s)) => Value::Int(std::sync::Arc::strong_count(s) as i64),
            _ => Value::Int(1),
        }),
    );

    // Pure-Rust HTTP/1.1 server, WebSocket RFC 6455 handshake, and Redis RESP2 client (v0.4.0)
    vm.register_native_function(
        "http_serve_once",
        Box::new(move |args: &[Value]| {
            if !caps.allow_net {
                return Value::Error("PermissionDenied: 'http_serve_once' requires --allow-net".to_string());
            }
            if args.len() != 3 {
                return Value::Error("http_serve_once expects 3 arguments (addr, status, body)".to_string());
            }
            if let (Value::String(addr), Value::Int(status), Value::String(body)) = (&args[0], &args[1], &args[2]) {
                match meridian_runtime::net_v040::http_serve_once_impl(addr, *status, body) {
                    Ok(req_line) => Value::Enum(0, vec![Value::String(req_line)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e)]),
                }
            } else {
                Value::Error("http_serve_once expects (String, Int, String)".to_string())
            }
        }),
    );
    vm.register_native_function(
        "ws_handshake",
        Box::new(|args: &[Value]| {
            if let Some(Value::String(k)) = args.first() {
                Value::String(meridian_runtime::net_v040::ws_handshake_impl(k))
            } else {
                Value::Error("ws_handshake expects 1 String argument".to_string())
            }
        }),
    );
    vm.register_native_function(
        "redis_connect",
        Box::new(move |args: &[Value]| {
            if !caps.allow_net {
                return Value::Error("PermissionDenied: 'redis_connect' requires --allow-net".to_string());
            }
            if let Some(Value::String(addr)) = args.first() {
                match meridian_runtime::net_v040::redis_connect_impl(addr) {
                    Ok(h) => Value::Enum(0, vec![Value::Int(h)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e)]),
                }
            } else {
                Value::Error("redis_connect expects 1 String argument".to_string())
            }
        }),
    );
    vm.register_native_function(
        "redis_cmd",
        Box::new(move |args: &[Value]| {
            if !caps.allow_net {
                return Value::Error("PermissionDenied: 'redis_cmd' requires --allow-net".to_string());
            }
            if args.len() != 2 {
                return Value::Error("redis_cmd expects 2 arguments (conn, cmd)".to_string());
            }
            if let (Value::Int(conn), Value::String(cmd)) = (&args[0], &args[1]) {
                match meridian_runtime::net_v040::redis_cmd_impl(*conn, cmd) {
                    Ok(reply) => Value::Enum(0, vec![Value::String(reply)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e)]),
                }
            } else {
                Value::Error("redis_cmd expects (Int, String)".to_string())
            }
        }),
    );

    vm.register_native_function(
        "json_stringify",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("json_stringify expects 1 argument".to_string());
            }
            let json_val = value_to_json(&args[0]);
            Value::String(serde_json::to_string(&json_val).unwrap_or_else(|_| "null".to_string()))
        }),
    );

    // --- std::net ---
    vm.register_native_function(
        "tcp_bind",
        Box::new(move |args: &[Value]| {
            if !caps.allow_net {
                return Value::Error("PermissionDenied: 'tcp_bind' requires --allow-net".to_string());
            }
            if args.len() != 1 {
                return Value::Error("tcp_bind expects 1 argument (address)".to_string());
            }
            if let Value::String(addr) = &args[0] {
                match std::net::TcpListener::bind(addr) {
                    Ok(listener) => {
                        Value::Enum(0, vec![Value::NativeObject("TcpListener".to_string(), std::sync::Arc::new(std::sync::Mutex::new(listener)))])
                    }
                    Err(e) => {
                        Value::Enum(1, vec![Value::String(e.to_string())])
                    }
                }
            } else {
                return Value::Error("tcp_bind expects a String address".to_string());
            }
        }),
    );

    vm.register_native_function(
        "tcp_accept",
        Box::new(move |args: &[Value]| {
            if !caps.allow_net {
                return Value::Error("PermissionDenied: 'tcp_accept' requires --allow-net".to_string());
            }
            if args.len() != 1 {
                return Value::Error("tcp_accept expects 1 argument (listener)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                let mut guard = obj.lock().unwrap();
                if let Some(listener) = guard.downcast_mut::<std::net::TcpListener>() {
                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            Value::Enum(0, vec![Value::NativeObject("TcpStream".to_string(), std::sync::Arc::new(std::sync::Mutex::new(stream)))])
                        }
                        Err(e) => {
                            Value::Enum(1, vec![Value::String(e.to_string())])
                        }
                    }
                } else {
                    return Value::Error("tcp_accept expects a TcpListener".to_string());
                }
            } else {
                return Value::Error("tcp_accept expects a TcpListener NativeObject".to_string());
            }
        }),
    );

    vm.register_native_function(
        "tcp_read",
        Box::new(move |args: &[Value]| {
            use std::io::Read;
            if !caps.allow_net {
                return Value::Error("PermissionDenied: 'tcp_read' requires --allow-net".to_string());
            }
            if args.len() != 1 {
                return Value::Error("tcp_read expects 1 argument (stream)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                let mut guard = obj.lock().unwrap();
                if let Some(stream) = guard.downcast_mut::<std::net::TcpStream>() {
                    let mut buffer = [0; 1024];
                    match stream.read(&mut buffer) {
                        Ok(size) => {
                            let s = String::from_utf8_lossy(&buffer[..size]).into_owned();
                            Value::Enum(0, vec![Value::String(s)])
                        }
                        Err(e) => {
                            Value::Enum(1, vec![Value::String(e.to_string())])
                        }
                    }
                } else {
                    return Value::Error("tcp_read expects a TcpStream".to_string());
                }
            } else {
                return Value::Error("tcp_read expects a TcpStream NativeObject".to_string());
            }
        }),
    );

    vm.register_native_function(
        "tcp_write",
        Box::new(move |args: &[Value]| {
            use std::io::Write;
            if !caps.allow_net {
                return Value::Error("PermissionDenied: 'tcp_write' requires --allow-net".to_string());
            }
            if args.len() != 2 {
                return Value::Error("tcp_write expects 2 arguments (stream, data)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                if let Value::String(data) = &args[1] {
                    let mut guard = obj.lock().unwrap();
                    if let Some(stream) = guard.downcast_mut::<std::net::TcpStream>() {
                        match stream.write_all(data.as_bytes()) {
                            Ok(_) => Value::Enum(0, vec![Value::Bool(true)]),
                            Err(e) => {
                                Value::Enum(1, vec![Value::String(e.to_string())])
                            }
                        }
                    } else {
                        return Value::Error("tcp_write expects a TcpStream".to_string());
                    }
                } else {
                    return Value::Error("tcp_write data must be String".to_string());
                }
            } else {
                return Value::Error("tcp_write expects a TcpStream NativeObject".to_string());
            }
        }),
    );

    // --- std::fs (extended) ---
    vm.register_native_function(
        "file_write",
        Box::new(move |args: &[Value]| {
            if !caps.allow_fs {
                return Value::Error("PermissionDenied: 'file_write' requires --allow-fs".to_string());
            }
            if args.len() != 2 {
                return Value::Error("file_write expects 2 arguments (path, content)".to_string());
            }
            if let (Value::String(path), Value::String(content)) = (&args[0], &args[1]) {
                match std::fs::write(path, content) {
                    Ok(_) => Value::Enum(0, vec![Value::Bool(true)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e.to_string())]),
                }
            } else {
                return Value::Error("file_write arguments must be String".to_string());
            }
        }),
    );

    vm.register_native_function(
        "file_append",
        Box::new(move |args: &[Value]| {
            use std::io::Write;
            if !caps.allow_fs {
                return Value::Error("PermissionDenied: 'file_append' requires --allow-fs".to_string());
            }
            if args.len() != 2 {
                return Value::Error("file_append expects 2 arguments (path, content)".to_string());
            }
            if let (Value::String(path), Value::String(content)) = (&args[0], &args[1]) {
                match std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    Ok(mut file) => {
                        match file.write_all(content.as_bytes()) {
                            Ok(_) => Value::Enum(0, vec![Value::Bool(true)]),
                            Err(e) => Value::Enum(1, vec![Value::String(e.to_string())]),
                        }
                    }
                    Err(e) => Value::Enum(1, vec![Value::String(e.to_string())]),
                }
            } else {
                return Value::Error("file_append arguments must be String".to_string());
            }
        }),
    );

    vm.register_native_function(
        "file_delete",
        Box::new(move |args: &[Value]| {
            if !caps.allow_fs {
                return Value::Error("PermissionDenied: 'file_delete' requires --allow-fs".to_string());
            }
            if args.len() != 1 {
                return Value::Error("file_delete expects 1 argument (path)".to_string());
            }
            if let Value::String(path) = &args[0] {
                match std::fs::remove_file(path) {
                    Ok(_) => Value::Enum(0, vec![Value::Bool(true)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e.to_string())]),
                }
            } else {
                return Value::Error("file_delete argument must be String".to_string());
            }
        }),
    );

    vm.register_native_function(
        "file_exists",
        Box::new(move |args: &[Value]| {
            if !caps.allow_fs {
                return Value::Error("PermissionDenied: 'file_exists' requires --allow-fs".to_string());
            }
            if args.len() != 1 {
                return Value::Error("file_exists expects 1 argument (path)".to_string());
            }
            if let Value::String(path) = &args[0] {
                Value::Bool(std::path::Path::new(path).exists())
            } else {
                return Value::Error("file_exists argument must be String".to_string());
            }
        }),
    );

    // --- std::process ---
    vm.register_native_function(
        "process_output",
        Box::new(move |args: &[Value]| {
            if !caps.allow_run {
                return Value::Error("PermissionDenied: 'process_output' requires --allow-run".to_string());
            }
            if args.len() != 2 {
                return Value::Error("process_output expects 2 arguments (command, array_or_vecdeque_args)".to_string());
            }
            if let Value::String(cmd) = &args[0] {
                let mut command = std::process::Command::new(cmd);
                match &args[1] {
                    Value::Array(arr) => {
                        let guard = arr.lock().unwrap();
                        for arg in guard.iter() {
                            if let Value::String(s) = arg {
                                command.arg(s);
                            }
                        }
                    }
                    Value::NativeObject(_, obj) => {
                        let guard = obj.lock().unwrap();
                        if let Some(deque) = guard.downcast_ref::<std::collections::VecDeque<Value>>() {
                            for arg in deque.iter() {
                                if let Value::String(s) = arg {
                                    command.arg(s);
                                }
                            }
                        } else {
                            return Value::Error("process_output args must be an Array or VecDeque".to_string());
                        }
                    }
                    _ => {
                        return Value::Error("process_output args must be an Array<String> or VecDeque".to_string());
                    }
                }
                match command.output() {
                    Ok(output) => {
                        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
                        Value::Enum(0, vec![Value::String(stdout)])
                    }
                    Err(e) => {
                        Value::Enum(1, vec![Value::String(e.to_string())])
                    }
                }
            } else {
                Value::Error("process_output command must be String".to_string())
            }
        }),
    );
    // --- FFI (Foreign Function Interface) ---
    vm.register_native_function(
        "dlopen",
        Box::new(move |args: &[Value]| {
            if !caps.allow_ffi {
                return Value::Error("PermissionDenied: 'dlopen' requires --allow-ffi".to_string());
            }
            if args.len() != 1 {
                return Value::Error("dlopen expects 1 argument (path)".to_string());
            }
            if let Value::String(path) = &args[0] {
                unsafe {
                    match libloading::Library::new(path) {
                        Ok(lib) => Value::Enum(0, vec![Value::NativeObject("Library".to_string(), std::sync::Arc::new(std::sync::Mutex::new(lib)))]),
                        Err(e) => {
                            Value::Enum(1, vec![Value::String(e.to_string())])
                        }
                    }
                }
            } else {
                return Value::Error("dlopen argument must be String".to_string());
            }
        }),
    );

    vm.register_native_function(
        "dlsym",
        Box::new(move |args: &[Value]| {
            if !caps.allow_ffi {
                return Value::Error("PermissionDenied: 'dlsym' requires --allow-ffi".to_string());
            }
            if args.len() != 3 {
                return Value::Error("dlsym expects 3 arguments (library, symbol_name, signature)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                if let (Value::String(sym), Value::String(sig)) = (&args[1], &args[2]) {
                    let guard = obj.lock().unwrap();
                    if let Some(lib) = guard.downcast_ref::<libloading::Library>() {
                        unsafe {
                            let sym_c = std::ffi::CString::new(sym.as_bytes()).unwrap();
                            match lib.get::<libloading::Symbol<unsafe extern "C" fn()>>(sym_c.as_bytes_with_nul()) {
                                Ok(symbol) => {
                                    let func_ptr: unsafe extern "C" fn() = **symbol;
                                    let ptr = func_ptr as usize as *mut std::ffi::c_void;
                                    let func = FFIFunction {
                                        ptr,
                                        signature: sig.clone(),
                                    };
                                    return Value::Enum(0, vec![Value::NativeObject("Function".to_string(), std::sync::Arc::new(std::sync::Mutex::new(func)))]);
                                }
                                Err(_e) => {
                                    return Value::Enum(1, vec![]);
                                }
                            }
                        }
                    } else {
                        return Value::Error("dlsym expects a libloading::Library NativeObject".to_string());
                    }
                } else {
                    return Value::Error("dlsym arguments must be String".to_string());
                }
            } else {
                return Value::Error("dlsym expects a Library NativeObject".to_string());
            }
        }),
    );

    vm.register_native_function(
        "dlcall",
        Box::new(move |args: &[Value]| {
            if !caps.allow_ffi {
                return Value::Error("PermissionDenied: 'dlcall' requires --allow-ffi".to_string());
            }
            if args.len() != 2 {
                return Value::Error("dlcall expects 2 arguments (function, vecdeque_args)".to_string());
            }
            if let Value::NativeObject(_, obj) = &args[0] {
                let guard = obj.lock().unwrap();
                if let Some(func) = guard.downcast_ref::<FFIFunction>() {
                    if let Value::NativeObject(_, args_obj) = &args[1] {
                        let args_guard = args_obj.lock().unwrap();
                        if let Some(deque) = args_guard.downcast_ref::<std::collections::VecDeque<Value>>() {
                            // Match signatures
                            match func.signature.as_str() {
                                "f64,f64->f64" => {
                                    if deque.len() != 2 { return Value::Error("dlcall signature f64,f64->f64 requires 2 arguments".to_string()); }
                                    if let (Value::Number(a), Value::Number(b)) = (&deque[0], &deque[1]) {
                                        let c_fn: unsafe extern "C" fn(f64, f64) -> f64 = unsafe { std::mem::transmute(func.ptr) };
                                        let res = unsafe { c_fn(*a, *b) };
                                        return Value::Enum(0, vec![Value::Number(res)]);
                                    } else {
                                        return Value::Error("dlcall arguments do not match signature".to_string());
                                    }
                                }
                                "f64->f64" => {
                                    if deque.len() != 1 { return Value::Error("dlcall signature f64->f64 requires 1 argument".to_string()); }
                                    if let Value::Number(a) = &deque[0] {
                                        let c_fn: unsafe extern "C" fn(f64) -> f64 = unsafe { std::mem::transmute(func.ptr) };
                                        let res = unsafe { c_fn(*a) };
                                        return Value::Enum(0, vec![Value::Number(res)]);
                                    } else {
                                        return Value::Error("dlcall arguments do not match signature".to_string());
                                    }
                                }
                                "->i64" => {
                                    let c_fn: unsafe extern "C" fn() -> i64 = unsafe { std::mem::transmute(func.ptr) };
                                    return Value::Enum(0, vec![Value::Int(unsafe { c_fn() })]);
                                }
                                "i64->i64" => {
                                    if deque.len() != 1 { return Value::Error("dlcall signature i64->i64 requires 1 argument".to_string()); }
                                    if let Value::Int(a) = &deque[0] {
                                        let c_fn: unsafe extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(func.ptr) };
                                        return Value::Enum(0, vec![Value::Int(unsafe { c_fn(*a) })]);
                                    } else {
                                        return Value::Error("dlcall arguments do not match signature".to_string());
                                    }
                                }
                                "i64,i64->i64" => {
                                    if deque.len() != 2 { return Value::Error("dlcall signature i64,i64->i64 requires 2 arguments".to_string()); }
                                    if let (Value::Int(a), Value::Int(b)) = (&deque[0], &deque[1]) {
                                        let c_fn: unsafe extern "C" fn(i64, i64) -> i64 = unsafe { std::mem::transmute(func.ptr) };
                                        return Value::Enum(0, vec![Value::Int(unsafe { c_fn(*a, *b) })]);
                                    } else {
                                        return Value::Error("dlcall arguments do not match signature".to_string());
                                    }
                                }
                                "str->i64" => {
                                    if deque.len() != 1 { return Value::Error("dlcall signature str->i64 requires 1 argument".to_string()); }
                                    if let Value::String(s) = &deque[0] {
                                        let c_str = std::ffi::CString::new(s.as_str()).unwrap();
                                        let c_fn: unsafe extern "C" fn(*const std::ffi::c_char) -> i64 = unsafe { std::mem::transmute(func.ptr) };
                                        return Value::Enum(0, vec![Value::Int(unsafe { c_fn(c_str.as_ptr()) })]);
                                    } else {
                                        return Value::Error("dlcall arguments do not match signature".to_string());
                                    }
                                }
                                "str->str" | "string->string" => {
                                    if deque.len() != 1 { return Value::Error("dlcall signature string->string requires 1 argument".to_string()); }
                                    if let Value::String(s) = &deque[0] {
                                        let c_str = std::ffi::CString::new(s.as_str()).unwrap();
                                        let c_fn: unsafe extern "C" fn(*const std::ffi::c_char) -> *const std::ffi::c_char = unsafe { std::mem::transmute(func.ptr) };
                                        let res_ptr = unsafe { c_fn(c_str.as_ptr()) };
                                        if res_ptr.is_null() {
                                            return Value::Enum(1, vec![Value::String("Null pointer".to_string())]);
                                        }
                                        let res_c_str = unsafe { std::ffi::CStr::from_ptr(res_ptr) };
                                        return Value::Enum(0, vec![Value::String(res_c_str.to_string_lossy().into_owned())]);
                                    } else {
                                        return Value::Error("dlcall arguments do not match signature".to_string());
                                    }
                                }
                                _ => Value::Error(format!("dlcall unsupported signature: {}", func.signature)),
                            }
                        } else {
                            return Value::Error("dlcall args must be a VecDeque".to_string());
                        }
                    } else {
                        return Value::Error("dlcall args must be a VecDeque NativeObject".to_string());
                    }
                } else {
                    return Value::Error("dlcall expects a FFIFunction NativeObject".to_string());
                }
            } else {
                return Value::Error("dlcall expects a NativeObject".to_string());
            }
        }),
    );
    vm.register_native_function(
        "string_split",
        Box::new(|args: &[Value]| {
            if args.len() != 2 {
                return Value::Error("string_split expects 2 arguments (string, delimiter)".to_string());
            }
            if let (Value::String(s), Value::String(delim)) = (&args[0], &args[1]) {
                let parts: Vec<Value> = s.split(delim).map(|part| Value::String(part.to_string())).collect();
                Value::Array(std::sync::Arc::new(std::sync::Mutex::new(parts)))
            } else {
                Value::Error("string_split arguments must be strings".to_string())
            }
        }),
    );

    vm.register_native_function(
        "string_contains",
        Box::new(|args: &[Value]| {
            if args.len() != 2 {
                return Value::Error("string_contains expects 2 arguments (string, pattern)".to_string());
            }
            if let (Value::String(s), Value::String(pattern)) = (&args[0], &args[1]) {
                Value::Bool(s.contains(pattern))
            } else {
                Value::Error("string_contains arguments must be strings".to_string())
            }
        }),
    );

    vm.register_native_function(
        "string_substring",
        Box::new(|args: &[Value]| {
            if args.len() != 3 {
                return Value::Error("string_substring expects 3 arguments (string, start, end)".to_string());
            }
            if let (Value::String(s), Value::Int(start), Value::Int(end)) = (&args[0], &args[1], &args[2]) {
                let start_idx = (*start).max(0) as usize;
                let end_idx = (*end).max(0) as usize;
                
                if start_idx <= end_idx && end_idx <= s.len() {
                    Value::String(s[start_idx..end_idx].to_string())
                } else {
                    Value::Error("string_substring indices out of bounds".to_string())
                }
            } else {
                Value::Error("string_substring arguments must be (String, Int, Int)".to_string())
            }
        }),
    );

    vm.register_native_function(
        "string_trim",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("string_trim expects 1 argument (String)".to_string());
            }
            if let Value::String(s) = &args[0] {
                Value::String(s.trim().to_string())
            } else {
                Value::Error("string_trim expects a String argument".to_string())
            }
        }),
    );

    vm.register_native_function(
        "string_replace",
        Box::new(|args: &[Value]| {
            if args.len() != 3 {
                return Value::Error("string_replace expects 3 arguments (s, from, to)".to_string());
            }
            if let (Value::String(s), Value::String(from), Value::String(to)) = (&args[0], &args[1], &args[2]) {
                Value::String(s.replace(from, to))
            } else {
                Value::Error("string_replace arguments must be Strings".to_string())
            }
        }),
    );

    let assert_eq_impl = |args: &[Value]| -> Value {
        if args.len() != 2 {
            return Value::Error("assert_eq expects 2 arguments".to_string());
        }
        if args[0] == args[1] {
            Value::Null
        } else {
            Value::Error(format!("Assertion failed: {:?} != {:?}", args[0], args[1]))
        }
    };
    vm.register_native_function("assert_eq", Box::new(assert_eq_impl));
    vm.register_native_function("assert_eq_str", Box::new(assert_eq_impl));

    vm.register_native_function(
        "string_concat",
        Box::new(|args: &[Value]| {
            if let (Some(Value::String(a)), Some(Value::String(b))) = (args.first(), args.get(1)) {
                Value::String(format!("{}{}", a, b))
            } else {
                Value::Error("string_concat expects 2 Strings".to_string())
            }
        }),
    );
    vm.register_native_function(
        "string_eq",
        Box::new(|args: &[Value]| {
            if let (Some(Value::String(a)), Some(Value::String(b))) = (args.first(), args.get(1)) {
                Value::Bool(a == b)
            } else {
                Value::Error("string_eq expects 2 Strings".to_string())
            }
        }),
    );
    vm.register_native_function(
        "string_ne",
        Box::new(|args: &[Value]| {
            if let (Some(Value::String(a)), Some(Value::String(b))) = (args.first(), args.get(1)) {
                Value::Bool(a != b)
            } else {
                Value::Error("string_ne expects 2 Strings".to_string())
            }
        }),
    );
    vm.register_native_function(
        "int_to_string",
        Box::new(|args: &[Value]| match args.first() {
            Some(Value::Int(n)) => Value::String(n.to_string()),
            _ => Value::Error("int_to_string expects an Int".to_string()),
        }),
    );
    vm.register_native_function(
        "number_to_string",
        Box::new(|args: &[Value]| match args.first() {
            Some(Value::Number(n)) => Value::String(n.to_string()),
            _ => Value::Error("number_to_string expects a Number".to_string()),
        }),
    );
    vm.register_native_function(
        "bool_to_string",
        Box::new(|args: &[Value]| match args.first() {
            Some(Value::Bool(b)) => Value::String(b.to_string()),
            _ => Value::Error("bool_to_string expects a Bool".to_string()),
        }),
    );
    vm.register_native_function(
        "string_to_string",
        Box::new(|args: &[Value]| match args.first() {
            Some(Value::String(s)) => Value::String(s.clone()),
            _ => Value::Error("string_to_string expects a String".to_string()),
        }),
    );

    vm.register_native_function(
        "sha256",
        Box::new(|args: &[Value]| match args.first() {
            Some(Value::String(s)) => Value::String(meridian_runtime::crypto::sha256_hex(s.as_bytes())),
            _ => Value::Error("sha256 expects a String".to_string()),
        }),
    );
    vm.register_native_function(
        "hmac_sha256",
        Box::new(|args: &[Value]| match (args.first(), args.get(1)) {
            (Some(Value::String(k)), Some(Value::String(d))) => {
                Value::String(meridian_runtime::crypto::hmac_sha256_hex(k.as_bytes(), d.as_bytes()))
            }
            _ => Value::Error("hmac_sha256 expects 2 Strings (key, data)".to_string()),
        }),
    );
    vm.register_native_function(
        "uuid_v4",
        Box::new(|_| Value::String(meridian_runtime::crypto::uuid_v4_string())),
    );
    vm.register_native_function(
        "http_get",
        Box::new(move |args: &[Value]| {
            if !caps.allow_net {
                return Value::Error("PermissionDenied: 'http_get' requires --allow-net".to_string());
            }
            match args.first() {
                Some(Value::String(url)) => match meridian_runtime::net_db::http_request("GET", url, None) {
                    Ok(body) => Value::Enum(0, vec![Value::String(body)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e)]),
                },
                _ => Value::Error("http_get expects a String URL".to_string()),
            }
        }),
    );
    vm.register_native_function(
        "http_post",
        Box::new(move |args: &[Value]| {
            if !caps.allow_net {
                return Value::Error("PermissionDenied: 'http_post' requires --allow-net".to_string());
            }
            match (args.first(), args.get(1), args.get(2)) {
                (Some(Value::String(url)), Some(Value::String(body)), Some(Value::String(ct))) => {
                    match meridian_runtime::net_db::http_request("POST", url, Some((body, ct))) {
                        Ok(resp) => Value::Enum(0, vec![Value::String(resp)]),
                        Err(e) => Value::Enum(1, vec![Value::String(e)]),
                    }
                }
                _ => Value::Error("http_post expects (url, body, content_type)".to_string()),
            }
        }),
    );
    vm.register_native_function(
        "sqlite_open",
        Box::new(move |args: &[Value]| {
            if !caps.allow_fs {
                return Value::Error("PermissionDenied: 'sqlite_open' requires --allow-fs".to_string());
            }
            match args.first() {
                Some(Value::String(path)) => match meridian_runtime::net_db::sqlite_open(path) {
                    Ok(h) => Value::Enum(0, vec![Value::Int(h)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e)]),
                },
                _ => Value::Error("sqlite_open expects a String path".to_string()),
            }
        }),
    );
    vm.register_native_function(
        "sqlite_exec",
        Box::new(move |args: &[Value]| {
            if !caps.allow_fs {
                return Value::Error("PermissionDenied: 'sqlite_exec' requires --allow-fs".to_string());
            }
            match (args.first(), args.get(1)) {
                (Some(Value::Int(db)), Some(Value::String(sql))) => {
                    match meridian_runtime::net_db::sqlite_exec(*db, sql) {
                        Ok(n) => Value::Enum(0, vec![Value::Int(n)]),
                        Err(e) => Value::Enum(1, vec![Value::String(e)]),
                    }
                }
                _ => Value::Error("sqlite_exec expects (Int, String)".to_string()),
            }
        }),
    );
    vm.register_native_function(
        "sqlite_query",
        Box::new(move |args: &[Value]| {
            if !caps.allow_fs {
                return Value::Error("PermissionDenied: 'sqlite_query' requires --allow-fs".to_string());
            }
            match (args.first(), args.get(1)) {
                (Some(Value::Int(db)), Some(Value::String(sql))) => {
                    match meridian_runtime::net_db::sqlite_query(*db, sql) {
                        Ok(rows) => Value::Enum(0, vec![Value::String(rows)]),
                        Err(e) => Value::Enum(1, vec![Value::String(e)]),
                    }
                }
                _ => Value::Error("sqlite_query expects (Int, String)".to_string()),
            }
        }),
    );

    vm.register_native_function(
        "py_eval",
        Box::new(move |args: &[Value]| {
            if !caps.allow_ffi {
                return Value::Error("PermissionDenied: 'py_eval' requires --allow-ffi".to_string());
            }
            match args.first() {
                Some(Value::String(expr)) => match meridian_runtime::py_bridge::py_eval(expr) {
                    Ok(res) => Value::Enum(0, vec![Value::String(res)]),
                    Err(e) => Value::Enum(1, vec![Value::String(e)]),
                },
                _ => Value::Error("py_eval expects (String)".to_string()),
            }
        }),
    );

    vm.register_native_function(
        "py_call",
        Box::new(move |args: &[Value]| {
            if !caps.allow_ffi {
                return Value::Error("PermissionDenied: 'py_call' requires --allow-ffi".to_string());
            }
            match (args.first(), args.get(1), args.get(2)) {
                (Some(Value::String(m)), Some(Value::String(f)), Some(Value::String(a))) => {
                    match meridian_runtime::py_bridge::py_call(m, f, a) {
                        Ok(res) => Value::Enum(0, vec![Value::String(res)]),
                        Err(e) => Value::Enum(1, vec![Value::String(e)]),
                    }
                }
                _ => Value::Error("py_call expects (String, String, String)".to_string()),
            }
        }),
    );

    vm.register_native_function(
        "regex_match",
        Box::new(|args: &[Value]| match (args.first(), args.get(1)) {
            (Some(Value::String(p)), Some(Value::String(t))) => {
                Value::Bool(meridian_runtime::regex_lite::regex_match(p, t))
            }
            _ => Value::Error("regex_match expects (String, String)".to_string()),
        }),
    );

    vm.register_native_function(
        "regex_find",
        Box::new(|args: &[Value]| match (args.first(), args.get(1)) {
            (Some(Value::String(p)), Some(Value::String(t))) => {
                match meridian_runtime::regex_lite::regex_find(p, t) {
                    Some(m) => Value::Enum(0, vec![Value::String(m)]),
                    None => Value::Enum(1, vec![]),
                }
            }
            _ => Value::Error("regex_find expects (String, String)".to_string()),
        }),
    );

    vm.register_native_function(
        "regex_replace",
        Box::new(|args: &[Value]| match (args.first(), args.get(1), args.get(2)) {
            (Some(Value::String(p)), Some(Value::String(t)), Some(Value::String(r))) => {
                Value::String(meridian_runtime::regex_lite::regex_replace(p, t, r))
            }
            _ => Value::Error("regex_replace expects (String, String, String)".to_string()),
        }),
    );

    vm.register_native_function(
        "time_format_iso",
        Box::new(|args: &[Value]| match (args.first(), args.get(1)) {
            (Some(Value::Int(ms)), Some(Value::Int(off))) => {
                Value::String(meridian_runtime::time_ext::time_format_iso(*ms, *off))
            }
            _ => Value::Error("time_format_iso expects (Int, Int)".to_string()),
        }),
    );

    vm.register_native_function(
        "time_parse_iso",
        Box::new(|args: &[Value]| match args.first() {
            Some(Value::String(iso)) => match meridian_runtime::time_ext::time_parse_iso(iso) {
                Ok(ms) => Value::Enum(0, vec![Value::Int(ms)]),
                Err(e) => Value::Enum(1, vec![Value::String(e)]),
            },
            _ => Value::Error("time_parse_iso expects (String)".to_string()),
        }),
    );

    vm.register_native_function(
        "time_add_days",
        Box::new(|args: &[Value]| match (args.first(), args.get(1)) {
            (Some(Value::Int(ms)), Some(Value::Int(days))) => {
                Value::Int(ms.saturating_add(days.saturating_mul(86_400_000)))
            }
            _ => Value::Error("time_add_days expects (Int, Int)".to_string()),
        }),
    );

    vm.register_native_function(
        "time_diff_ms",
        Box::new(|args: &[Value]| match (args.first(), args.get(1)) {
            (Some(Value::Int(a)), Some(Value::Int(b))) => Value::Int(a.saturating_sub(*b)),
            _ => Value::Error("time_diff_ms expects (Int, Int)".to_string()),
        }),
    );

    let len_impl = |args: &[Value]| -> Value {
        if args.len() != 1 {
            return Value::Error("len expects 1 argument".to_string());
        }
        match &args[0] {
            Value::String(s) => Value::Int(s.len() as i64),
            Value::Array(arr) => Value::Int(arr.lock().unwrap().len() as i64),
            Value::NativeObject(tag, obj) => {
                let guard = obj.lock().unwrap();
                match tag.as_str() {
                    "HashMap" => Value::Int(guard.downcast_ref::<std::collections::HashMap<String, Value>>().map(|m| m.len()).unwrap_or(0) as i64),
                    "HashSet" => Value::Int(guard.downcast_ref::<std::collections::HashSet<String>>().map(|s| s.len()).unwrap_or(0) as i64),
                    "VecDeque" => Value::Int(guard.downcast_ref::<std::collections::VecDeque<Value>>().map(|d| d.len()).unwrap_or(0) as i64),
                    _ => Value::Error(format!("len unsupported for NativeObject '{}'", tag)),
                }
            }
            _ => Value::Error("len expects a String, Array, or collection".to_string()),
        }
    };
    vm.register_native_function("len", Box::new(len_impl));
    vm.register_native_function("array_len", Box::new(len_impl));
    vm.register_native_function("string_len", Box::new(len_impl));

    vm.register_native_function(
        "array_push",
        Box::new(|args: &[Value]| {
            if args.len() != 2 {
                return Value::Error("array_push expects 2 arguments (array, value)".to_string());
            }
            if let Value::Array(arr) = &args[0] {
                arr.lock().unwrap().push(args[1].clone());
                Value::Null
            } else {
                Value::Error("array_push expects an Array as first argument".to_string())
            }
        }),
    );

    vm.register_native_function(
        "array_pop",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("array_pop expects 1 argument (array)".to_string());
            }
            if let Value::Array(arr) = &args[0] {
                match arr.lock().unwrap().pop() {
                    Some(v) => Value::Enum(0, vec![v]),
                    None => Value::Enum(1, vec![]),
                }
            } else {
                Value::Error("array_pop expects an Array".to_string())
            }
        }),
    );

    vm.register_native_function(
        "read_dir",
        Box::new(move |args: &[Value]| {
            if !caps.allow_fs {
                return Value::Error("PermissionDenied: 'read_dir' requires --allow-fs".to_string());
            }
            if args.len() != 1 {
                return Value::Error("read_dir expects 1 argument (path)".to_string());
            }
            if let Value::String(path) = &args[0] {
                match fs::read_dir(path) {
                    Ok(entries) => {
                        let mut out = Vec::new();
                        for e in entries.flatten() {
                            out.push(Value::String(e.path().to_string_lossy().into_owned()));
                        }
                        Value::Enum(0, vec![Value::Array(std::sync::Arc::new(std::sync::Mutex::new(out)))])
                    }
                    Err(e) => Value::Enum(1, vec![Value::String(e.to_string())]),
                }
            } else {
                Value::Error("read_dir expects a String path".to_string())
            }
        }),
    );

    vm.register_native_function(
        "env_var",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("env_var expects 1 argument (key)".to_string());
            }
            if let Value::String(key) = &args[0] {
                match std::env::var(key) {
                    Ok(v) => Value::Enum(0, vec![Value::String(v)]),
                    Err(_) => Value::Enum(1, vec![]),
                }
            } else {
                Value::Error("env_var expects a String key".to_string())
            }
        }),
    );

    vm.register_native_function(
        "env_args",
        Box::new(|args: &[Value]| {
            if !args.is_empty() {
                return Value::Error("env_args expects 0 arguments".to_string());
            }
            let cli_args: Vec<Value> = std::env::args().map(Value::String).collect();
            Value::Array(std::sync::Arc::new(std::sync::Mutex::new(cli_args)))
        }),
    );

    vm.register_native_function(
        "time_now_ms",
        Box::new(|args: &[Value]| {
            if !args.is_empty() {
                return Value::Error("time_now_ms expects 0 arguments".to_string());
            }
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            Value::Int(ms)
        }),
    );

    vm.register_native_function(
        "sleep_ms",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("sleep_ms expects 1 argument (Int)".to_string());
            }
            if let Value::Int(ms) = args[0] {
                if ms > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(ms as u64));
                }
                Value::Null
            } else {
                Value::Error("sleep_ms expects an Int".to_string())
            }
        }),
    );

    vm.register_native_function(
        "math_sqrt",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("math_sqrt expects 1 argument (Number)".to_string());
            }
            if let Value::Number(x) = args[0] {
                Value::Number(x.sqrt())
            } else {
                Value::Error("math_sqrt expects a Number".to_string())
            }
        }),
    );

    vm.register_native_function(
        "math_pow",
        Box::new(|args: &[Value]| {
            if args.len() != 2 {
                return Value::Error("math_pow expects 2 arguments (Number, Number)".to_string());
            }
            if let (Value::Number(b), Value::Number(e)) = (&args[0], &args[1]) {
                Value::Number(b.powf(*e))
            } else {
                Value::Error("math_pow expects two Numbers".to_string())
            }
        }),
    );

    vm.register_native_function(
        "math_floor",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("math_floor expects 1 argument (Number)".to_string());
            }
            if let Value::Number(x) = args[0] {
                Value::Number(x.floor())
            } else {
                Value::Error("math_floor expects a Number".to_string())
            }
        }),
    );

    vm.register_native_function(
        "math_ceil",
        Box::new(|args: &[Value]| {
            if args.len() != 1 {
                return Value::Error("math_ceil expects 1 argument (Number)".to_string());
            }
            if let Value::Number(x) = args[0] {
                Value::Number(x.ceil())
            } else {
                Value::Error("math_ceil expects a Number".to_string())
            }
        }),
    );
}

fn value_to_json(val: &Value) -> serde_json::Value {
    match val {
        Value::Null => serde_json::Value::Null,
        Value::Bool(b) => serde_json::Value::Bool(*b),
        Value::Int(i) => serde_json::json!(i),
        Value::Number(n) => serde_json::json!(n),
        Value::String(s) => serde_json::Value::String(s.clone()),
        Value::Array(arr) => {
            let guard = arr.lock().unwrap();
            serde_json::Value::Array(guard.iter().map(value_to_json).collect())
        }
        Value::NativeObject(_, obj) => {
            let guard = obj.lock().unwrap();
            if let Some(v) = guard.downcast_ref::<serde_json::Value>() {
                v.clone()
            } else if let Some(map) = guard.downcast_ref::<std::collections::HashMap<String, Value>>() {
                let mut out = serde_json::Map::new();
                for (k, v) in map {
                    out.insert(k.clone(), value_to_json(v));
                }
                serde_json::Value::Object(out)
            } else {
                serde_json::Value::Null
            }
        }
        _ => serde_json::Value::String(format!("{}", val)),
    }
}

pub struct FFIFunction {
    pub ptr: *mut std::ffi::c_void,
    pub signature: String,
}

unsafe impl Send for FFIFunction {}
unsafe impl Sync for FFIFunction {}

#[cfg(test)]
mod tests {
    use super::*;
    use meridian_ir::{Chunk, ConstValue, Opcode, ProgramIR};

    #[test]
    fn test_runtime_capabilities_block_unauthorized_calls() {
        let mut vm = VM::new();
        register_with_capabilities(&mut vm, RuntimeCapabilities::default());

        for (fn_name, arg_count, args) in [
            ("read_file", 1, vec![ConstValue::String("Cargo.toml".to_string())]),
            ("tcp_bind", 1, vec![ConstValue::String("127.0.0.1:0".to_string())]),
            ("dlopen", 1, vec![ConstValue::String("libc.dylib".to_string())]),
        ] {
            let mut instructions = Vec::new();
            for (i, _) in args.iter().enumerate() {
                instructions.push(Opcode::LoadConst(i, i));
            }
            instructions.push(Opcode::Call(arg_count, fn_name.to_string(), 0, arg_count));
            let ir = ProgramIR {
                main_chunk: Chunk { constants: args, instructions, ..Default::default() },
                ..Default::default()
            };
            let err = vm.run(&ir).unwrap_err();
            assert!(err.message.contains("PermissionDenied"), "Expected PermissionDenied for {}, got: {}", fn_name, err.message);
        }
    }

    #[test]
    fn test_new_dsa_and_math_stdlib_functions() {
        let mut vm = VM::new();
        register_all(&mut vm);

        let ir = ProgramIR {
            main_chunk: Chunk {
                constants: vec![
                    ConstValue::Int(10),
                    ConstValue::Int(20),
                    ConstValue::Int(2),
                    ConstValue::Number(9.0),
                    ConstValue::Number(3.0),
                ],
                instructions: vec![
                    Opcode::LoadConst(0, 0),
                    Opcode::MakeArray(1, 0, 1),
                    Opcode::LoadConst(2, 1),
                    Opcode::Call(3, "array_push".to_string(), 1, 2),
                    Opcode::Call(4, "len".to_string(), 1, 1),
                    Opcode::LoadConst(5, 2),
                    Opcode::Eq(6, 4, 5, false),
                    Opcode::Call(7, "assert".to_string(), 6, 1),
                    Opcode::LoadConst(8, 3),
                    Opcode::Call(9, "math_sqrt".to_string(), 8, 1),
                    Opcode::LoadConst(10, 4),
                    Opcode::Call(11, "assert_eq".to_string(), 9, 2),
                ],
                ..Default::default()
            },
            ..Default::default()
        };
        assert!(vm.run(&ir).is_ok());
    }
}
