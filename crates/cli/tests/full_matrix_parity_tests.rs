use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn meridian_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_meridian"))
}

fn run_vm(file: &Path) -> (bool, String, String) {
    let out = Command::new(meridian_bin())
        .args(["run", file.to_str().unwrap()])
        .output()
        .expect("Failed to run VM");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

fn run_aot(file: &Path) -> (bool, String, String) {
    let build = Command::new(meridian_bin())
        .args(["build", file.to_str().unwrap()])
        .output()
        .expect("Failed to build AOT");
    if !build.status.success() {
        return (
            false,
            String::from_utf8_lossy(&build.stdout).to_string(),
            String::from_utf8_lossy(&build.stderr).to_string(),
        );
    }
    let exe = file.with_extension("");
    let run = Command::new(&exe).output().expect("Failed to run AOT binary");
    let _ = fs::remove_file(&exe);
    (
        run.status.success(),
        String::from_utf8_lossy(&run.stdout).to_string(),
        String::from_utf8_lossy(&run.stderr).to_string(),
    )
}

#[test]
fn test_v022_operators_and_stdlib_vm_aot_parity() {
    let tmp = std::env::temp_dir().join("meridian_v022_matrix_test");
    let _ = fs::create_dir_all(&tmp);
    let src_path = tmp.join("matrix.mer");
    let code = r#"
fn main() {
    // Modulo & Logical NOT
    let a: Int = 17 % 5;
    print(a);
    let b: Number = 7.5 % 2.0;
    print(b);
    let t: Bool = true;
    print(!t);
    print(!false);

    // Math builtins
    print(math_sqrt(16.0));
    print(math_pow(2.0, 5.0));
    print(math_floor(3.9));
    print(math_ceil(3.1));

    // HashSet builtins
    let hs = hashset_new();
    hashset_insert(hs, "alpha");
    print(hashset_contains(hs, "alpha"));
    print(hashset_contains(hs, "beta"));

    // String builtins
    print(string_trim("  meridian  "));
    print(string_replace("a-b-c", "-", "_"));
    print(string_substring("meridian", 0, 4));
    let parts = string_split("x,y,z", ",");
    print(len(parts));

    // Safe json_stringify on non-map and HashMap -> json_stringify roundtrip
    print(json_stringify(42));
    let hm = hashmap_new();
    hashmap_insert(hm, "lang", "meridian");
    print(json_stringify(hm));
}
"#;
    fs::write(&src_path, code).unwrap();

    let (vm_ok, vm_out, vm_err) = run_vm(&src_path);
    assert!(vm_ok, "VM failed: {}", vm_err);
    let (aot_ok, aot_out, aot_err) = run_aot(&src_path);
    assert!(aot_ok, "AOT failed: {}", aot_err);

    assert_eq!(vm_out.trim(), aot_out.trim(), "VM vs AOT output mismatch:\nVM:\n{}\nAOT:\n{}", vm_out, aot_out);
    assert!(aot_out.contains("2\n"));
    assert!(aot_out.contains("1.5\n"));
    assert!(aot_out.contains("false\n"));
    assert!(aot_out.contains("true\n"));
    assert!(aot_out.contains("32\n"));
    assert!(aot_out.contains("meridian\n"));
    assert!(aot_out.contains("a_b_c\n"));
    assert!(aot_out.contains("meri\n"));
    assert!(aot_out.contains("42\n"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_v022_div_by_zero_clean_error_and_mer0155_suppression() {
    let tmp = std::env::temp_dir().join("meridian_v022_safety_test");
    let _ = fs::create_dir_all(&tmp);

    // 1. Clean div-by-zero in AOT (no SIGILL)
    let div_path = tmp.join("div_zero.mer");
    fs::write(&div_path, "fn main() { let z: Int = 0; print(10 / z); }").unwrap();
    let (aot_ok, _out, aot_err) = run_aot(&div_path);
    assert!(!aot_ok, "Division by zero should exit non-zero");
    assert!(aot_err.contains("Division by zero"), "Expected clean Division by zero error, got: {}", aot_err);

    // 2. No cascading MER0155 on Error type
    let err_path = tmp.join("no_cascade.mer");
    fs::write(&err_path, "fn main() { let x = unknown_var.method(); }").unwrap();
    let check = Command::new(meridian_bin())
        .args(["check", "--ai-diagnostics", err_path.to_str().unwrap()])
        .output()
        .expect("Failed to run check");
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(stderr.contains("MER0100"), "Expected MER0100, got: {}", stderr);
    assert!(!stderr.contains("MER0155"), "Unexpected cascading MER0155: {}", stderr);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_v022_standalone_binary_outside_target() {
    let tmp = std::env::temp_dir().join("meridian_v022_standalone");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let copied_cli = tmp.join("meridian");
    fs::copy(meridian_bin(), &copied_cli).unwrap();
    let src = tmp.join("hello.mer");
    fs::write(&src, "fn main() { let s: String = \"meridian\" + \"_v022\"; print(s); }").unwrap();

    let build = Command::new(&copied_cli)
        .args(["build", src.to_str().unwrap()])
        .env("HOME", &tmp)
        .output()
        .expect("Failed to run standalone build");
    assert!(build.status.success(), "Standalone build failed: {}", String::from_utf8_lossy(&build.stderr));

    let exe = tmp.join("hello");
    let run = Command::new(&exe).output().expect("Failed to run built binary");
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "meridian_v022");

    let _ = fs::remove_dir_all(&tmp);
}
