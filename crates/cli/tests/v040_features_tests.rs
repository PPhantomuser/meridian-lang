use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::time::Duration;

fn meridian_bin() -> &'static str {
    env!("CARGO_BIN_EXE_meridian")
}

fn temp_file(name: &str, content: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("meridian_v040_tests");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(name);
    fs::write(&path, content).expect("write temp .mer file");
    path
}

#[test]
fn test_v040_nested_json_string_for_weak_and_ws_vm_aot_parity() {
    let src = r#"
fn main() -> Int {
    let parsed = json_parse("{\"user\":{\"name\":\"rajat\"}}").unwrap();
    let user = hashmap_get(parsed, "user").unwrap();
    let name: String = hashmap_get(user, "name").unwrap();
    print(name);

    for ch in "abc" {
        print(ch);
    }

    let arr = [1, 2, 3];
    let w: Int = weak_new(arr);
    assert(weak_upgrade(w).is_some());
    weak_drop(w);
    assert(weak_upgrade(w).is_none());

    let accept: String = ws_handshake("dGhlIHNhbXBsZSBub25jZQ==");
    print(accept);
    return 0;
}
"#;
    let path = temp_file("v040_parity.mer", src);
    let expected = "rajat\na\nb\nc\ns3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

    let vm = Command::new(meridian_bin())
        .args(["run", path.to_str().unwrap()])
        .output()
        .expect("run vm");
    assert!(
        vm.status.success(),
        "vm failed: {}{}",
        String::from_utf8_lossy(&vm.stdout),
        String::from_utf8_lossy(&vm.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&vm.stdout).trim(), expected);

    let build = Command::new(meridian_bin())
        .args(["build", path.to_str().unwrap()])
        .output()
        .expect("run build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let aot = Command::new(path.with_extension(""))
        .output()
        .expect("run aot");
    assert!(
        aot.status.success(),
        "aot failed: {}{}",
        String::from_utf8_lossy(&aot.stdout),
        String::from_utf8_lossy(&aot.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&aot.stdout).trim(), expected);
}

#[test]
fn test_v040_standalone_range_rejected_cleanly() {
    let path = temp_file(
        "v040_bad_range.mer",
        "fn main() -> Int { let r = 0..5; return 0; }\n",
    );
    let out = Command::new(meridian_bin())
        .args(["check", path.to_str().unwrap()])
        .output()
        .expect("run check");
    assert!(!out.status.success(), "expected MER0164 error");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(combined.contains("MER0164"), "expected MER0164, got: {}", combined);
}

#[test]
fn test_v040_http_serve_once_and_redis_loopback_vm_aot() {
    // Test http_serve_once in VM
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let http_addr = probe.local_addr().unwrap().to_string();
    drop(probe);

    let http_src = format!(
        r#"fn main() -> Int {{
    let req = unsafe {{ http_serve_once("{}", 200, "hello_v040") }}.unwrap();
    print(req);
    return 0;
}}"#,
        http_addr
    );
    let http_path = temp_file("v040_http.mer", &http_src);
    let client_addr = http_addr.clone();
    let client = std::thread::spawn(move || {
        for _ in 0..30 {
            if let Ok(mut s) = TcpStream::connect(&client_addr) {
                s.write_all(b"GET /ok HTTP/1.1\r\nHost: localhost\r\n\r\n")
                    .unwrap();
                let mut resp = String::new();
                let _ = s.read_to_string(&mut resp);
                return resp;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        String::new()
    });
    let vm_http = Command::new(meridian_bin())
        .args(["run", "--allow-net", http_path.to_str().unwrap()])
        .output()
        .expect("run vm http");
    let resp = client.join().unwrap();
    assert!(vm_http.status.success(), "vm http failed: {}", String::from_utf8_lossy(&vm_http.stderr));
    assert!(resp.contains("hello_v040"), "unexpected resp: {}", resp);
    assert_eq!(String::from_utf8_lossy(&vm_http.stdout).trim(), "GET /ok HTTP/1.1");

    // Test redis_connect + redis_cmd against mock RESP2 server in AOT
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let redis_addr = listener.local_addr().unwrap().to_string();
    let srv = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let mut buf = [0u8; 256];
        let _ = s.read(&mut buf);
        s.write_all(b"+PONG\r\n").unwrap();
    });
    let redis_src = format!(
        r#"fn main() -> Int {{
    let c = unsafe {{ redis_connect("{}") }}.unwrap();
    let reply = unsafe {{ redis_cmd(c, "PING") }}.unwrap();
    print(reply);
    return 0;
}}"#,
        redis_addr
    );
    let redis_path = temp_file("v040_redis.mer", &redis_src);
    let build = Command::new(meridian_bin())
        .args(["build", "--allow-net", redis_path.to_str().unwrap()])
        .output()
        .expect("build redis");
    assert!(build.status.success(), "redis build failed: {}", String::from_utf8_lossy(&build.stderr));
    let aot = Command::new(redis_path.with_extension(""))
        .output()
        .expect("run redis aot");
    srv.join().unwrap();
    assert!(aot.status.success(), "redis aot failed: {}", String::from_utf8_lossy(&aot.stderr));
    assert_eq!(String::from_utf8_lossy(&aot.stdout).trim(), "PONG");
}

#[test]
fn test_v040_wasm32_string_concat_and_closures() {
    let src = r#"
fn main() -> Int {
    let msg = "hi_" + "wasm";
    print(msg);
    let base: Int = 10;
    let add_base = |x: Int| -> Int { return x + base; };
    return add_base(32);
}
"#;
    let path = temp_file("v040_wasm_full.mer", src);
    let build = Command::new(meridian_bin())
        .args(["build", "--target", "wasm32", path.to_str().unwrap()])
        .output()
        .expect("build wasm32");
    assert!(
        build.status.success(),
        "wasm32 build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let wasm_path = path.with_extension("wasm");
    if Command::new("node").arg("--version").output().is_ok() {
        let js = format!(
            "const fs=require('fs');const buf=fs.readFileSync({});let out='';WebAssembly.instantiate(buf,{{env:{{print_i64:()=>{{}},print_f64:()=>{{}},print_str:(p)=>{{const m=new Uint8Array(r.instance.exports.memory.buffer);let e=p;while(m[e]!==0)e++;out=new TextDecoder().decode(m.slice(p,e));}},print_bool:()=>{{}}}}}}).then(inst=>{{globalThis.r=inst;const v=inst.instance.exports.main();console.log(out+'|'+v.toString());}});",
            serde_json::to_string(wasm_path.to_str().unwrap()).unwrap()
        );
        let run = Command::new("node").args(["-e", &js]).output().expect("node run");
        assert!(
            run.status.success(),
            "node wasm failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "hi_wasm|42");
    }
}
