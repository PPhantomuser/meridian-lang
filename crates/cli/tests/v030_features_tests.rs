use std::fs;
use std::process::Command;

fn meridian_bin() -> &'static str {
    env!("CARGO_BIN_EXE_meridian")
}

fn temp_file(name: &str, content: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("meridian_v030_tests");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(name);
    fs::write(&path, content).expect("write temp .mer file");
    path
}

#[test]
fn test_v030_for_array_unwrap_deref_and_contracts_vm_aot_parity() {
    let src = r#"
fn safe_div(a: Int, b: Int) -> Int
    requires b != 0
    ensures result * b <= a
{
    return a / b;
}

fn main() -> Int {
    let nums = [10, 20, 30];
    let mut sum: Int = 0;
    for x in nums {
        sum = sum + x;
    }
    print(sum);

    let mut val: Int = 5;
    {
        let r: &mut Int = &mut val;
        *r = 42;
    }
    print(val);

    let popped: Option<Int> = array_pop(nums);
    let last: Int = popped.unwrap();
    print(last);

    print(safe_div(20, 4));
    return 0;
}
"#;
    let path = temp_file("v030_parity.mer", src);

    let check = Command::new(meridian_bin())
        .args(["check", path.to_str().unwrap()])
        .output()
        .expect("run check");
    assert!(
        check.status.success(),
        "check failed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let vm = Command::new(meridian_bin())
        .args(["run", path.to_str().unwrap()])
        .output()
        .expect("run vm");
    assert!(
        vm.status.success(),
        "vm failed: {}",
        String::from_utf8_lossy(&vm.stderr)
    );
    let vm_out = String::from_utf8_lossy(&vm.stdout).trim().to_string();
    assert_eq!(vm_out, "60\n42\n30\n5");

    let build = Command::new(meridian_bin())
        .args(["build", path.to_str().unwrap()])
        .output()
        .expect("run build");
    assert!(
        build.status.success(),
        "build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );

    let bin = path.with_extension("");
    let aot = Command::new(&bin).output().expect("run aot");
    assert!(
        aot.status.success(),
        "aot failed: {}",
        String::from_utf8_lossy(&aot.stderr)
    );
    let aot_out = String::from_utf8_lossy(&aot.stdout).trim().to_string();
    assert_eq!(aot_out, vm_out);
}

#[test]
fn test_v030_effect_annotations_and_contract_rejection() {
    // Missing !fs effect when caller declares !net only must fail with MER0160
    let bad_eff = temp_file(
        "v030_bad_effect.mer",
        r#"
fn read_something() -> Result<String, String> !net {
    return unsafe { read_file("nope.txt") };
}
fn main() -> Int { return 0; }
"#,
    );
    let out = Command::new(meridian_bin())
        .args(["check", "--allow-all", bad_eff.to_str().unwrap()])
        .output()
        .expect("run check");
    assert!(!out.status.success(), "expected missing effect error");
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(combined.contains("MER0160"), "expected MER0160, got: {}", combined);

    // Violated `requires` contract must abort at runtime
    let bad_req = temp_file(
        "v030_bad_requires.mer",
        r#"
fn must_pos(x: Int) -> Int requires x > 0 {
    return x;
}
fn main() -> Int {
    print(must_pos(-3));
    return 0;
}
"#,
    );
    let vm_req = Command::new(meridian_bin())
        .args(["run", bad_req.to_str().unwrap()])
        .output()
        .expect("run bad requires");
    assert!(!vm_req.status.success(), "expected requires contract failure");
}

#[test]
fn test_v030_recursive_json_parse_and_process_output_array() {
    let src = r#"
fn main() -> Int {
    let parsed = json_parse("{\"user\":{\"name\":\"rajat\"},\"nums\":[1,2,3]}");
    assert(parsed.is_ok());

    let args: [String] = ["hello_v030"];
    let res = unsafe { process_output("echo", args) };
    assert(res.is_ok());
    let text = res.unwrap();
    assert(string_contains(text, "hello_v030"));
    print("OK");
    return 0;
}
"#;
    let path = temp_file("v030_json_proc.mer", src);
    let vm = Command::new(meridian_bin())
        .args(["run", "--allow-run", path.to_str().unwrap()])
        .output()
        .expect("run vm");
    assert!(
        vm.status.success(),
        "vm failed: {}{}",
        String::from_utf8_lossy(&vm.stdout),
        String::from_utf8_lossy(&vm.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&vm.stdout).trim(), "OK");

    let build = Command::new(meridian_bin())
        .args(["build", "--allow-run", path.to_str().unwrap()])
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
    assert_eq!(String::from_utf8_lossy(&aot.stdout).trim(), "OK");
}

#[test]
fn test_v030_wasm32_arrays_and_for_loop() {
    let src = r#"
fn main() -> Int {
    let nums = [1, 2, 3, 4];
    let mut sum: Int = 0;
    for x in nums {
        sum = sum + x;
    }
    return sum;
}
"#;
    let path = temp_file("v030_wasm_arr.mer", src);
    let build = Command::new(meridian_bin())
        .args(["build", "--target", "wasm32", path.to_str().unwrap()])
        .output()
        .expect("run wasm build");
    assert!(
        build.status.success(),
        "wasm32 build failed: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let wasm_path = path.with_extension("wasm");
    assert!(wasm_path.exists());

    // Verify execution via Node.js if available
    if Command::new("node").arg("--version").output().is_ok() {
        let js = format!(
            "const fs=require('fs');const buf=fs.readFileSync({});WebAssembly.instantiate(buf,{{env:{{print_i64:()=>{{}},print_f64:()=>{{}},print_str:()=>{{}},print_bool:()=>{{}}}}}}).then(r=>console.log(r.instance.exports.main().toString()));",
            serde_json::to_string(wasm_path.to_str().unwrap()).unwrap()
        );
        let run = Command::new("node").args(["-e", &js]).output().expect("node run");
        assert!(
            run.status.success(),
            "node wasm exec failed: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "10");
    }
}
