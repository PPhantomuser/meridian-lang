#![allow(unused)]
use clap::{Parser as ClapParser, Subcommand};
use meridian_lexer::Lexer;
use meridian_parser::Parser;
use meridian_semantic::SemanticAnalyzer;
use meridian_ir::Compiler;
use meridian_vm::VM;
use std::fs;
use std::collections::{HashSet, HashMap};
use std::path::{Path, PathBuf};
use meridian_diagnostics::{Diagnostic, DiagnosticCategory, Span};
use meridian_ast::{Program, Stmt};

mod resolver;
mod dap;




#[derive(ClapParser)]
#[command(name = "meridian")]
#[command(version)]
#[command(about = "Meridian compiler and toolchain", long_about = None)]
struct Cli {
    #[arg(long, global = true)]
    ai_diagnostics: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Run { 
        file: Option<String>,
        #[arg(long)]
        release: bool,
        #[arg(long)]
        allow_net: bool,
        #[arg(long)]
        allow_fs: bool,
        #[arg(long)]
        allow_run: bool,
        #[arg(long)]
        allow_ffi: bool,
        #[arg(long)]
        allow_all: bool,
    },

    Ast { file: String },
    Check { 
        file: String,
        #[arg(long)]
        allow_net: bool,
        #[arg(long)]
        allow_fs: bool,
        #[arg(long)]
        allow_run: bool,
        #[arg(long)]
        allow_ffi: bool,
        #[arg(long)]
        allow_all: bool,
    },
    Fmt { file: String },
    Lint { file: String },
    Test { 
        file: Option<String>,
        #[arg(long)]
        workspace: bool,
        #[arg(long)]
        allow_net: bool,
        #[arg(long)]
        allow_fs: bool,
        #[arg(long)]
        allow_run: bool,
        #[arg(long)]
        allow_ffi: bool,
        #[arg(long)]
        allow_all: bool,
    },
    Build {
        file: Option<String>,
        #[arg(long, default_value = "native")]
        target: String,
        #[arg(long)]
        allow_net: bool,
        #[arg(long)]
        allow_fs: bool,
        #[arg(long)]
        allow_run: bool,
        #[arg(long)]
        allow_ffi: bool,
        #[arg(long)]
        allow_all: bool,
    },
    Audit,
    Lsp,
    Dap,
    New { name: String },
    Repl,
    Pkg {
        #[command(subcommand)]
        cmd: PkgCommands,
    },
}

#[derive(Subcommand)]
pub enum PkgCommands {
    Add {
        name: String,
        #[arg(long)]
        version: Option<String>,
    },
    Fetch,
    Search { name: String },
    Login {
        #[arg(long)]
        token: Option<String>,
    },
    Publish { source: String, commit: String },
}

fn print_diagnostics(diagnostics: &[Diagnostic], ai_mode: bool) {
    if ai_mode {
        let json = serde_json::to_string_pretty(&diagnostics).unwrap();
        eprintln!("{}", json);
    } else {
        for diag in diagnostics {
            eprintln!("{}", diag.render(None, None));
        }
    }
}

fn resolve_entry_file(dir: &Path, prefer_lib: bool) -> Option<PathBuf> {
    let candidates = if prefer_lib {
        ["lib.mer", "main.mer", "lib.mr", "main.mr"]
    } else {
        ["main.mer", "lib.mer", "main.mr", "lib.mr"]
    };
    let src = dir.join("src");
    candidates.into_iter().map(|f| src.join(f)).find(|p| p.exists())
}

fn load_module(
    file_path: &Path,
    visited: &mut HashSet<PathBuf>,
    diagnostics: &mut Vec<Diagnostic>,
    resolved_paths: Option<&HashMap<String, PathBuf>>,
) -> Option<Program> {
    let canonical_path = match std::fs::canonicalize(file_path) {
        Ok(p) => p,
        Err(_) => {
            diagnostics.push(Diagnostic::new(
                format!("Failed to resolve file: {}", file_path.display()),
                "MER0201".to_string(),
                Span::new(0, 0),
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
    };

    if visited.contains(&canonical_path) {
        diagnostics.push(Diagnostic::new(
            format!("Cyclic dependency detected: {}", canonical_path.display()),
            "MER0200".to_string(),
            Span::new(0, 0),
            DiagnosticCategory::Semantic,
            None,
        ));
        return None;
    }

    visited.insert(canonical_path.clone());

    let source = match fs::read_to_string(&canonical_path) {
        Ok(s) => s,
        Err(_) => {
            diagnostics.push(Diagnostic::new(
                format!("Failed to read file: {}", canonical_path.display()),
                "MER0202".to_string(),
                Span::new(0, 0),
                DiagnosticCategory::Syntax,
                None,
            ));
            return None;
        }
    };

    let lexer = Lexer::new(&source);
    let mut parser = Parser::new(lexer);
    let program = parser.parse_program();

    for d in parser.diagnostics {
        diagnostics.push(d);
    }

    let mut flattened_statements = Vec::new();
    let parent_dir = canonical_path.parent().unwrap_or_else(|| Path::new(""));

    for stmt in program.statements {
        if let Stmt::Import(import_path, span) = stmt {
            let mut next_path;
            
            if import_path.starts_with("http://") || import_path.starts_with("https://") {
                let cache_dir = std::env::temp_dir().join("meridian_cache");
                let _ = std::fs::create_dir_all(&cache_dir);
                let hash = {
                    use std::collections::hash_map::DefaultHasher;
                    use std::hash::{Hash, Hasher};
                    let mut hasher = DefaultHasher::new();
                    import_path.hash(&mut hasher);
                    hasher.finish()
                };
                let cached_file = cache_dir.join(format!("{:016x}.mer", hash));
                if !cached_file.exists() {
                    match ureq::get(&import_path).call() {
                        Ok(response) => {
                            if let Ok(text) = response.into_string() {
                                let _ = std::fs::write(&cached_file, text);
                            }
                        }
                        Err(e) => {
                            diagnostics.push(Diagnostic::new(
                                format!("Failed to fetch URL '{}': {}", import_path, e),
                                "MER0205".to_string(),
                                span,
                                DiagnosticCategory::Semantic,
                                None,
                            ));
                            continue;
                        }
                    }
                }
                next_path = cached_file;
            } else {
                next_path = parent_dir.join(&import_path);
                
                // Check if it's a dependency from Meridian.toml
                if !next_path.exists() {
                    if let Some(paths) = resolved_paths {
                        if let Some(dep_path) = paths.get(&import_path) {
                            if let Some(entry) = resolve_entry_file(dep_path, true) {
                                next_path = entry;
                            } else {
                                diagnostics.push(Diagnostic::new(
                                    format!("Could not find src/lib.mer or src/main.mer in dependency '{}'", import_path),
                                    "MER0203".to_string(),
                                    span,
                                    DiagnosticCategory::Semantic,
                                    None,
                                ));
                            }
                        }
                    }
                }
            }

            if let Some(mut imported_program) = load_module(&next_path, visited, diagnostics, resolved_paths) {
                flattened_statements.append(&mut imported_program.statements);
            }
        } else {
            flattened_statements.push(stmt);
        }
    }

    Some(Program { statements: flattened_statements })
}

fn main() {
    let cli = Cli::parse();

    match &cli.command {
        Commands::Audit => {
            let current_dir = std::env::current_dir().unwrap();
            let toml_path = current_dir.join("Meridian.toml");
            if !toml_path.exists() {
                eprintln!("Error: Meridian.toml not found");
                std::process::exit(1);
            }
            let toml_str = fs::read_to_string(&toml_path).unwrap();
            let manifest: resolver::manifest::MeridianManifest = toml::from_str(&toml_str).unwrap_or_else(|e| {
                eprintln!("Failed to parse Meridian.toml: {}", e);
                std::process::exit(1);
            });
            
            let result = resolver::solve(&current_dir, &manifest, false);
            
            let mut failed = false;
            for diag in result.diagnostics {
                match diag {
                    resolver::diagnostics::ResolverDiagnostic::ChecksumMismatch { package, expected, actual } => {
                        println!("[FAIL] {} (expected: {}, actual: {})", package, expected, actual);
                        failed = true;
                    }
                    _ => {
                        println!("[FAIL] Dependency error: {:?}", diag);
                        failed = true;
                    }
                }
            }
            if !failed {
                if let Some(deps) = manifest.dependencies {
                    for name in deps.keys() {
                        println!("[PASS] {}", name);
                    }
                }
                println!("Audit passed successfully.");
            } else {
                std::process::exit(1);
            }
        }
        Commands::Lsp => {
            meridian_lsp::run_server();
        }
        Commands::Dap => {
            dap::start_dap_stdio();
        }
        Commands::New { name } => {
            if let Err(e) = scaffold_project(name) {
                eprintln!("Error creating project '{}': {}", name, e);
                std::process::exit(1);
            }
            println!("Created Meridian project '{}'", name);
            println!("  cd {} && meridian run", name);
        }
        Commands::Repl => {
            run_repl();
        }
        Commands::Pkg { cmd } => {
            match cmd {
                PkgCommands::Add { name, version } => {
                    if !resolver::registry::is_valid_package_name(name) {
                        eprintln!("Error: Invalid package name '{}'", name);
                        std::process::exit(1);
                    }
                    let current_dir = std::env::current_dir().unwrap();
                    let toml_path = current_dir.join("Meridian.toml");
                    if !toml_path.exists() {
                        eprintln!("Error: Meridian.toml not found in current directory. Run `meridian new <name>` first.");
                        std::process::exit(1);
                    }
                    let known_std = [
                        "meridian-std", "meridian-agent", "meridian-web", "meridian-cli",
                        "meridian-ffi", "meridian-core", "meridian-math", "meridian-py",
                        "meridian-crypto", "meridian-http", "meridian-db", "meridian-thread",
                        "meridian-regex", "meridian-time",
                    ];
                    let ver_spec = if let Some(v) = version {
                        v.clone()
                    } else if let Some(index) = resolver::registry::get_package_index(name) {
                        index.versions.first().map(|v| v.version.clone()).unwrap_or_else(|| "0.2.2".to_string())
                    } else if known_std.contains(&name.as_str()) {
                        "0.2.2".to_string()
                    } else {
                        eprintln!("Error: Package '{}' not found in registry or standard package catalog.", name);
                        std::process::exit(1);
                    };

                    let mut toml_str = fs::read_to_string(&toml_path).unwrap();
                    let dep_line = format!("{} = \"{}\"", name, ver_spec);
                    if toml_str.contains(&format!("{} =", name)) {
                        println!("Package '{}' is already listed in Meridian.toml.", name);
                    } else if toml_str.contains("[dependencies]") {
                        toml_str.push_str(&format!("\n{}\n", dep_line));
                        fs::write(&toml_path, &toml_str).unwrap();
                        println!("Added {} to Meridian.toml", dep_line);
                    } else {
                        toml_str.push_str(&format!("\n[dependencies]\n{}\n", dep_line));
                        fs::write(&toml_path, &toml_str).unwrap();
                        println!("Added [dependencies] and {} to Meridian.toml", dep_line);
                    }

                    if known_std.contains(&name.as_str()) {
                        println!("Resolved standard package '{}' ({}).", name, ver_spec);
                    } else {
                        let manifest: resolver::manifest::MeridianManifest = toml::from_str(&toml_str).unwrap_or_else(|e| {
                            eprintln!("Failed to parse Meridian.toml: {}", e);
                            std::process::exit(1);
                        });
                        let result = resolver::solve(&current_dir, &manifest, false);
                        if !result.diagnostics.is_empty() {
                            for diag in &result.diagnostics {
                                eprintln!("{}", serde_json::to_string_pretty(diag).unwrap());
                            }
                            std::process::exit(1);
                        }
                        println!("Fetched '{}' ({}) successfully.", name, ver_spec);
                    }
                }
                PkgCommands::Fetch => {
                    let current_dir = std::env::current_dir().unwrap();
                    let toml_path = current_dir.join("Meridian.toml");
                    if !toml_path.exists() {
                        eprintln!("Error: Meridian.toml not found");
                        std::process::exit(1);
                    }
                    let toml_str = fs::read_to_string(&toml_path).unwrap();
                    let manifest: resolver::manifest::MeridianManifest = toml::from_str(&toml_str).unwrap_or_else(|e| {
                        eprintln!("Failed to parse Meridian.toml: {}", e);
                        std::process::exit(1);
                    });
                    
                    let result = resolver::solve(&current_dir, &manifest, false);
                    let mut has_errors = false;
                    for diag in &result.diagnostics {
                        let json = serde_json::to_string_pretty(diag).unwrap();
                        eprintln!("{}", json);
                        has_errors = true;
                    }
                    if has_errors {
                        std::process::exit(1);
                    }
                    println!("Fetched dependencies successfully.");
                }
                PkgCommands::Search { name } => {
                    if let Some(index) = resolver::registry::get_package_index(name) {
                        println!("Package: {}", index.name);
                        println!("Available Versions:");
                        for v in index.versions {
                            println!("  - {} (source: {})", v.version, v.source);
                        }
                    } else {
                        eprintln!("Package '{}' not found in registry.", name);
                    }
                }
                PkgCommands::Login { token } => {
                    let tok = match token {
                        Some(t) => t.clone(),
                        None => {
                            eprintln!("Reading token from MERIDIAN_REGISTRY_TOKEN or stdin...");
                            if let Ok(env_tok) = std::env::var("MERIDIAN_REGISTRY_TOKEN") {
                                env_tok
                            } else {
                                let mut line = String::new();
                                let _ = std::io::stdin().read_line(&mut line);
                                line
                            }
                        }
                    };
                    match resolver::registry::save_credentials_token(&tok) {
                        Ok(path) => println!("Saved registry token to {}", path.display()),
                        Err(e) => {
                            eprintln!("Login error: {}", e);
                            std::process::exit(1);
                        }
                    }
                }
                PkgCommands::Publish { source, commit } => {
                    let current_dir = std::env::current_dir().unwrap();
                    let toml_path = current_dir.join("Meridian.toml");
                    if !toml_path.exists() {
                        eprintln!("Error: Meridian.toml not found in current directory.");
                        std::process::exit(1);
                    }
                    
                    let toml_str = fs::read_to_string(&toml_path).unwrap();
                    let manifest: resolver::manifest::MeridianManifest = toml::from_str(&toml_str).unwrap_or_else(|e| {
                        eprintln!("Error parsing Meridian.toml: {}", e);
                        std::process::exit(1);
                    });
                    
                    let pkg_name = manifest.package.name;
                    let version = manifest.package.version;
                    
                    let mut deps = HashMap::new();
                    if let Some(dependencies) = manifest.dependencies {
                        for (dep_name, dep) in dependencies {
                            if let resolver::manifest::Dependency::Version(ver) = dep {
                                deps.insert(dep_name, ver);
                            }
                        }
                    }
                    
                    let deps_opt = if deps.is_empty() { None } else { Some(deps) };
                    match resolver::registry::generate_publish_payload(&pkg_name, &version, source, commit, deps_opt) {
                        Ok(json) => {
                            if let (Ok(api_base), Some(tok)) = (
                                std::env::var("MERIDIAN_REGISTRY_API"),
                                resolver::registry::load_credentials_token(),
                            ) {
                                match resolver::registry::publish_to_registry(&api_base, &tok, &pkg_name, &json) {
                                    Ok(resp) => {
                                        println!("Published {} v{} to {}! {}", pkg_name, version, api_base, resp);
                                        return;
                                    }
                                    Err(e) => {
                                        eprintln!("{}", e);
                                        std::process::exit(1);
                                    }
                                }
                            }
                            let index_file = resolver::registry::get_index_dir().join(format!("{}.json", pkg_name));
                            let _ = fs::write(&index_file, &json);
                            println!("Successfully generated registry metadata for {} v{} (cached at {})!\n", pkg_name, version, index_file.display());
                            println!("To publish to a hosted registry, run `meridian pkg login --token <TOKEN>` and set MERIDIAN_REGISTRY_API,");
                            println!("or submit a Pull Request to https://github.com/meridian-lang/registry with `index/{}.json`:\n", pkg_name);
                            println!("{}", json);
                        }
                        Err(e) => {
                            eprintln!("Error generating metadata: {}", e);
                            std::process::exit(1);
                        }
                    }
                }
            }
        }
        Commands::Build { file, target, allow_net, allow_fs, allow_run, allow_ffi, allow_all } => {
            let mut visited = HashSet::new();
            let mut diagnostics = Vec::new();
            
            let mut resolved_paths_map = None;
            let mut entry_file = PathBuf::new();

            if let Some(f) = file {
                entry_file = PathBuf::from(f);
            } else {
                let current_dir = std::env::current_dir().unwrap();
                let toml_path = current_dir.join("Meridian.toml");
                if toml_path.exists() {
                    let toml_str = fs::read_to_string(&toml_path).unwrap();
                    let manifest: resolver::manifest::MeridianManifest = toml::from_str(&toml_str).unwrap();
                    let result = resolver::solve(&current_dir, &manifest, false);
                    resolved_paths_map = Some(result.resolved_paths);
                    
                    if let Some(entry) = resolve_entry_file(&current_dir, false) {
                        entry_file = entry;
                    } else {
                        eprintln!("Error: Neither src/main.mer nor src/lib.mer found in package");
                        std::process::exit(1);
                    }
                } else {
                    eprintln!("Error: No file specified and no Meridian.toml found");
                    std::process::exit(1);
                }
            }

            let program_opt = load_module(&entry_file, &mut visited, &mut diagnostics, resolved_paths_map.as_ref());
            if let Some(mut program) = program_opt {
                if !diagnostics.is_empty() {
                    print_diagnostics(&diagnostics, cli.ai_diagnostics);
                    let has_errors = diagnostics.iter().any(|d| matches!(d.category, DiagnosticCategory::Syntax | DiagnosticCategory::Semantic | DiagnosticCategory::Lexical));
                    if has_errors { std::process::exit(1); }
                }

                let mut analyzer = SemanticAnalyzer::new();
                if *allow_net { analyzer.capabilities.insert("--allow-net".to_string()); }
                if *allow_fs { analyzer.capabilities.insert("--allow-fs".to_string()); }
                if *allow_run { analyzer.capabilities.insert("--allow-run".to_string()); }
                if *allow_ffi { analyzer.capabilities.insert("--allow-ffi".to_string()); }
                if *allow_all { analyzer.capabilities.insert("--allow-all".to_string()); }
                analyzer.analyze_program(&program);

                if !analyzer.diagnostics.is_empty() {
                    print_diagnostics(&analyzer.diagnostics, cli.ai_diagnostics);
                    std::process::exit(1);
                }

                program.statements.extend(analyzer.get_monomorphized_statements());
                let struct_layouts = analyzer.get_struct_layouts();
                let enum_layouts = analyzer.get_enum_layouts();
                let mut compiler = Compiler::new(analyzer.type_map, analyzer.resolved_names, analyzer.auto_borrows, struct_layouts, enum_layouts);
                let program_ir = compiler.compile(&program);

                if target == "wasm32" || target == "wasm" {
                    let mut wasm = meridian_backend_cranelift::WasmCompiler::new();
                    let wasm_bytes = match wasm.compile_to_wasm(&program_ir) {
                        Ok(bytes) => bytes,
                        Err(e) => {
                            eprintln!("WASM Compilation Error: {}", e);
                            std::process::exit(1);
                        }
                    };
                    let wasm_path = entry_file.with_extension("wasm");
                    fs::write(&wasm_path, wasm_bytes).unwrap();
                    println!("Successfully built WebAssembly module: {}", wasm_path.display());
                    return;
                }

                let caps_mask: u64 = if *allow_all {
                    15
                } else {
                    (*allow_fs as u64)
                        | ((*allow_net as u64) << 1)
                        | ((*allow_run as u64) << 2)
                        | ((*allow_ffi as u64) << 3)
                };

                // Incremental AOT build cache keyed by compiler version, target, caps, and full IR debug hash
                let cache_dir = std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(|h| PathBuf::from(h).join(".meridian").join("cache"));
                let cache_key = {
                    use sha2::{Digest, Sha256};
                    let mut hasher = Sha256::new();
                    hasher.update(env!("CARGO_PKG_VERSION").as_bytes());
                    hasher.update(b":");
                    hasher.update(target.as_bytes());
                    hasher.update(b":");
                    hasher.update(caps_mask.to_le_bytes());
                    hasher.update(b":");
                    hasher.update(format!("{:?}", program_ir.main_chunk.instructions).as_bytes());
                    hasher.update(format!("{:?}", program_ir.main_chunk.constants).as_bytes());
                    let mut fn_names: Vec<&String> = program_ir.functions.keys().collect();
                    fn_names.sort();
                    for name in fn_names {
                        if let Some((chunk, is_async, argc)) = program_ir.functions.get(name) {
                            hasher.update(name.as_bytes());
                            hasher.update([*is_async as u8]);
                            hasher.update((*argc as u64).to_le_bytes());
                            hasher.update(format!("{:?}", chunk.instructions).as_bytes());
                            hasher.update(format!("{:?}", chunk.constants).as_bytes());
                        }
                    }
                    hex::encode(hasher.finalize())
                };
                let cached_obj = cache_dir.as_ref().map(|d| d.join(format!("{}.o", cache_key)));
                let object_bytes = if let Some(ref cpath) = cached_obj {
                    if let Ok(bytes) = fs::read(cpath) {
                        bytes
                    } else {
                        let aot = meridian_backend_cranelift::AOTCompiler::new();
                        let bytes = match aot.compile_to_object_with_caps(&program_ir, caps_mask) {
                            Ok(b) => b,
                            Err(e) => {
                                eprintln!("AOT Compilation Error: {}", e);
                                std::process::exit(1);
                            }
                        };
                        if let Some(ref d) = cache_dir {
                            let _ = fs::create_dir_all(d);
                            let _ = fs::write(cpath, &bytes);
                        }
                        bytes
                    }
                } else {
                    let aot = meridian_backend_cranelift::AOTCompiler::new();
                    match aot.compile_to_object_with_caps(&program_ir, caps_mask) {
                        Ok(b) => b,
                        Err(e) => {
                            eprintln!("AOT Compilation Error: {}", e);
                            std::process::exit(1);
                        }
                    }
                };
                let obj_path = entry_file.with_extension("o");
                let bin_path = if cfg!(target_os = "windows") {
                    entry_file.with_extension("exe")
                } else {
                    entry_file.with_extension("")
                };
                let c_runtime_path = entry_file.with_file_name("meridian_runtime.c");
                fs::write(&obj_path, object_bytes).unwrap();

                let runtime_lib = {
                    let lib_names: &[&str] = if cfg!(target_os = "windows") {
                        &["meridian_runtime.lib", "libmeridian_runtime.a"]
                    } else {
                        &["libmeridian_runtime.a"]
                    };
                    let mut candidates = Vec::new();
                    if let Ok(exe) = std::env::current_exe() {
                        if let Some(dir) = exe.parent() {
                            for name in lib_names {
                                candidates.push(dir.join(name));
                                if let Some(parent) = dir.parent() {
                                    candidates.push(parent.join(name));
                                    candidates.push(parent.join("lib").join(name));
                                }
                            }
                        }
                    }
                    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
                        let home_path = PathBuf::from(home);
                        for name in lib_names {
                            candidates.push(home_path.join(".meridian").join("lib").join(name));
                            candidates.push(home_path.join(".meridian").join("bin").join(name));
                        }
                    }
                    if !cfg!(target_os = "windows") {
                        for name in lib_names {
                            candidates.push(PathBuf::from("/usr/local/lib/meridian").join(name));
                            candidates.push(PathBuf::from("/usr/local/lib").join(name));
                        }
                    }
                    candidates.into_iter().find(|p| p.is_file())
                };

                if runtime_lib.is_some() {
                    let entry_c = r#"
int main(int argc, char** argv) {
    extern int meridian_main();
    return meridian_main();
}
"#;
                    fs::write(&c_runtime_path, entry_c).unwrap();
                } else {
                    let runtime_c = r#"
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static uint64_t g_meridian_caps = 0;

void meridian_set_caps(uint64_t caps) {
    g_meridian_caps = caps;
}

void* meridian_alloc(size_t size) {
    return calloc(1, size > 0 ? size : 1);
}

void meridian_release(void* ptr) {
    if (ptr) free(ptr);
}

int64_t meridian_arc_refcount(int64_t ptr) {
    return ptr ? 1 : 0;
}

char* meridian_string_concat(const char* a, const char* b) {
    const char* sa = a ? a : "";
    const char* sb = b ? b : "";
    size_t la = strlen(sa);
    size_t lb = strlen(sb);
    char* out = (char*)meridian_alloc(la + lb + 1);
    if (out) {
        memcpy(out, sa, la);
        memcpy(out + la, sb, lb);
        out[la + lb] = '\0';
    }
    return out;
}

char* meridian_string_to_string(const char* s) {
    if (!s) {
        char* out = (char*)meridian_alloc(1);
        if (out) out[0] = '\0';
        return out;
    }
    size_t len = strlen(s);
    char* out = (char*)meridian_alloc(len + 1);
    if (out) {
        memcpy(out, s, len + 1);
    }
    return out;
}

void meridian_div_by_zero(void) {
    fprintf(stderr, "RuntimeError: Division by zero\n");
    exit(1);
}

void meridian_print_option(int64_t ptr) {
    if (!ptr) { printf("None\n"); return; }
    int64_t* p = (int64_t*)ptr;
    if (p[0] == 0) printf("Some(%lld)\n", (long long)p[1]);
    else printf("None\n");
}

void meridian_print_result(int64_t ptr) {
    if (!ptr) { printf("Err(null)\n"); return; }
    int64_t* p = (int64_t*)ptr;
    if (p[0] == 0) printf("Ok(%lld)\n", (long long)p[1]);
    else printf("Err(%s)\n", p[1] ? (const char*)p[1] : "err");
}

void print_f64(double val) {
    printf("%g\n", val);
}

void print_i64(int64_t val) {
    printf("%lld\n", (long long)val);
}

void print_bool(int64_t val) {
    printf("%s\n", val ? "true" : "false");
}

void print_str(const char* val) {
    printf("%s\n", val ? val : "");
}

int main(int argc, char** argv) {
    (void)argc;
    (void)argv;
    extern int meridian_main();
    return meridian_main();
}
"#;
                    fs::write(&c_runtime_path, runtime_c).unwrap();
                }

                let linked = link_aot_executable(&obj_path, &c_runtime_path, runtime_lib.as_deref(), &bin_path);
                if linked {
                    println!("Successfully built executable: {}", bin_path.display());
                } else {
                    eprintln!("Error: Linker failed to create executable");
                    std::process::exit(1);
                }
            } else {
                print_diagnostics(&diagnostics, cli.ai_diagnostics);
                std::process::exit(1);
            }
        }
        Commands::Run { file, release, allow_net, allow_fs, allow_run, allow_ffi, allow_all } => {
            let mut visited = HashSet::new();
            let mut diagnostics = Vec::new();
            
            let mut resolved_paths_map = None;
            let mut entry_file = PathBuf::new();

            if let Some(f) = file {
                entry_file = PathBuf::from(f);
            } else {
                // Look for Meridian.toml
                let current_dir = std::env::current_dir().unwrap();
                let toml_path = current_dir.join("Meridian.toml");
                if toml_path.exists() {
                    let toml_str = fs::read_to_string(&toml_path).unwrap();
                    match toml::from_str::<resolver::manifest::MeridianManifest>(&toml_str) {
                        Ok(m) => {
                            let result = resolver::solve(&current_dir, &m, false);
                            let mut has_errors = false;
                            for diag in &result.diagnostics {
                                let json = serde_json::to_string_pretty(diag).unwrap();
                                eprintln!("{}", json);
                                has_errors = true;
                            }
                            if has_errors {
                                std::process::exit(1);
                            }
                            resolved_paths_map = Some(result.resolved_paths);
                            
                            if let Some(entry) = resolve_entry_file(&current_dir, false) {
                                entry_file = entry;
                            } else {
                                eprintln!("Error: Neither src/main.mer nor src/lib.mer found in package");
                                std::process::exit(1);
                            }
                        }
                        Err(e) => {
                            eprintln!("Failed to parse Meridian.toml: {}", e);
                            std::process::exit(1);
                        }
                    }
                } else {
                    eprintln!("Error: No file specified and no Meridian.toml found in current directory");
                    std::process::exit(1);
                }
            }

            let program = load_module(&entry_file, &mut visited, &mut diagnostics, resolved_paths_map.as_ref());
            
            if !diagnostics.is_empty() {
                print_diagnostics(&diagnostics, cli.ai_diagnostics);
                std::process::exit(1);
            }

            let mut program = program.unwrap();

            let mut semantic = SemanticAnalyzer::new();
            if *allow_net { semantic.capabilities.insert("--allow-net".to_string()); }
            if *allow_fs { semantic.capabilities.insert("--allow-fs".to_string()); }
            if *allow_run { semantic.capabilities.insert("--allow-run".to_string()); }
            if *allow_ffi { semantic.capabilities.insert("--allow-ffi".to_string()); }
            if *allow_all { semantic.capabilities.insert("--allow-all".to_string()); }
            semantic.analyze_program(&program);
            
            if !semantic.diagnostics.is_empty() {
                print_diagnostics(&semantic.diagnostics, cli.ai_diagnostics);
                std::process::exit(1);
            }

            program.statements.extend(semantic.get_monomorphized_statements());
            let struct_layouts = semantic.get_struct_layouts();
            let enum_layouts = semantic.get_enum_layouts();
            let mut compiler = Compiler::new(semantic.type_map, semantic.resolved_names, semantic.auto_borrows, struct_layouts, enum_layouts);
            let program_ir = compiler.compile(&program);

            if *release {
                let mut jit = meridian_backend_cranelift::JITCompiler::new();
                jit.compile_and_run(&program_ir);
            } else {
                let mut vm = VM::new();
                let caps = meridian_stdlib::RuntimeCapabilities {
                    allow_fs: *allow_fs || *allow_all,
                    allow_net: *allow_net || *allow_all,
                    allow_run: *allow_run || *allow_all,
                    allow_ffi: *allow_ffi || *allow_all,
                };
                meridian_stdlib::register_with_capabilities(&mut vm, caps);
                if let Err(e) = vm.run(&program_ir) {
                    eprintln!("Runtime Error: {}", e.message);
                    eprintln!("Stack Trace:");
                    for (func, ip) in e.stack_trace {
                        eprintln!("  at {} (ip: {})", func, ip);
                    }
                    std::process::exit(1);
                }
            }
        }
        Commands::Ast { file } => {
            let mut visited = HashSet::new();
            let mut diagnostics = Vec::new();
            let program = load_module(Path::new(file), &mut visited, &mut diagnostics, None);
            
            if !diagnostics.is_empty() {
                print_diagnostics(&diagnostics, cli.ai_diagnostics);
                std::process::exit(1);
            }

            let json = serde_json::to_string_pretty(&program.unwrap()).unwrap();
            println!("{}", json);
        }
        Commands::Check { file, allow_net, allow_fs, allow_run, allow_ffi, allow_all } => {
            let mut visited = HashSet::new();
            let mut diagnostics = Vec::new();
            let program = load_module(Path::new(file), &mut visited, &mut diagnostics, None);
            
            if !diagnostics.is_empty() {
                print_diagnostics(&diagnostics, cli.ai_diagnostics);
                std::process::exit(1);
            }

            let program = program.unwrap();

            let mut semantic = SemanticAnalyzer::new();
            if *allow_net { semantic.capabilities.insert("--allow-net".to_string()); }
            if *allow_fs { semantic.capabilities.insert("--allow-fs".to_string()); }
            if *allow_run { semantic.capabilities.insert("--allow-run".to_string()); }
            if *allow_ffi { semantic.capabilities.insert("--allow-ffi".to_string()); }
            if *allow_all { semantic.capabilities.insert("--allow-all".to_string()); }
            semantic.analyze_program(&program);
            
            if !semantic.diagnostics.is_empty() {
                print_diagnostics(&semantic.diagnostics, cli.ai_diagnostics);
                std::process::exit(1);
            } else {
                println!("[]");
            }
        }
        Commands::Fmt { file } => {
            let source = fs::read_to_string(file).expect("Failed to read file");
            let lexer = Lexer::new(&source);
            let mut parser = Parser::new(lexer);
            let program = parser.parse_program();

            if !parser.diagnostics.is_empty() {
                print_diagnostics(&parser.diagnostics, cli.ai_diagnostics);
                std::process::exit(1);
            }

            let formatter = meridian_fmt::Formatter::new();
            let formatted = formatter.format_program(&program);
            fs::write(file, formatted).expect("Failed to write formatted file");
        }
        Commands::Lint { file } => {
            let mut visited = HashSet::new();
            let mut diagnostics = Vec::new();
            let program = load_module(Path::new(file), &mut visited, &mut diagnostics, None);
            
            if !diagnostics.is_empty() {
                if cli.ai_diagnostics {
                    let json = serde_json::to_string_pretty(&diagnostics).unwrap();
                    println!("{}", json);
                } else {
                    print_diagnostics(&diagnostics, false);
                }
                std::process::exit(1);
            }

            let program = program.unwrap();

            let mut semantic = SemanticAnalyzer::new();
            semantic.analyze_program(&program);
            
            let mut all_diagnostics = semantic.diagnostics.clone();
            
            let mut linter = meridian_lint::Linter::new();
            linter.lint_program(&program, &semantic);
            
            all_diagnostics.extend(linter.diagnostics);
            
            if !all_diagnostics.is_empty() {
                if cli.ai_diagnostics {
                    let json = serde_json::to_string_pretty(&all_diagnostics).unwrap();
                    println!("{}", json);
                } else {
                    print_diagnostics(&all_diagnostics, false);
                }
                std::process::exit(1);
            } else {
                println!("[]");
            }
        }
        Commands::Test { file, workspace, allow_net, allow_fs, allow_run, allow_ffi, allow_all } => {
            let mut visited = HashSet::new();
            let mut diagnostics = Vec::new();
            let mut test_programs = Vec::new();

            if *workspace {
                // Find all .mer files in current directory and subdirectories
                let mut dirs = vec![PathBuf::from(".")];
                while let Some(dir) = dirs.pop() {
                    if let Ok(entries) = fs::read_dir(dir) {
                        for entry in entries.flatten() {
                            let path = entry.path();
                            if path.is_dir() {
                                if !path.ends_with("target") && !path.ends_with(".git") {
                                    dirs.push(path);
                                }
                            } else if path.extension().is_some_and(|ext| ext == "mer") {
                                if let Some(prog) = load_module(&path, &mut visited, &mut diagnostics, None) {
                                    test_programs.push(prog);
                                }
                            }
                        }
                    }
                }
            } else if let Some(f) = file {
                if let Some(prog) = load_module(Path::new(&f), &mut visited, &mut diagnostics, None) {
                    test_programs.push(prog);
                }
            } else {
                eprintln!("Either a file or --workspace must be provided.");
                std::process::exit(1);
            }
            
            if !diagnostics.is_empty() {
                print_diagnostics(&diagnostics, cli.ai_diagnostics);
                std::process::exit(1);
            }

            let mut passed = 0;
            let mut failed = 0;
            let mut all_coverage = HashMap::new();
            let mut total_ir_instructions = 0;

            for mut program in test_programs {
                let mut semantic = SemanticAnalyzer::new();
                if *allow_net { semantic.capabilities.insert("--allow-net".to_string()); }
                if *allow_fs { semantic.capabilities.insert("--allow-fs".to_string()); }
                if *allow_run { semantic.capabilities.insert("--allow-run".to_string()); }
                if *allow_ffi { semantic.capabilities.insert("--allow-ffi".to_string()); }
                if *allow_all { semantic.capabilities.insert("--allow-all".to_string()); }
                semantic.analyze_program(&program);
                
                if !semantic.diagnostics.is_empty() {
                    print_diagnostics(&semantic.diagnostics, cli.ai_diagnostics);
                    std::process::exit(1);
                }

                let mut test_functions = Vec::new();
                for stmt in &program.statements {
                    if let Stmt::Function { name, attributes, .. } = stmt {
                        if attributes.contains(&"test".to_string()) {
                            test_functions.push(name.clone());
                        }
                    }
                }

                if test_functions.is_empty() {
                    continue;
                }

                program.statements.extend(semantic.get_monomorphized_statements());
                let struct_layouts = semantic.get_struct_layouts();
                let enum_layouts = semantic.get_enum_layouts();
                let compiler = Compiler::new(semantic.type_map, semantic.resolved_names, semantic.auto_borrows, struct_layouts, enum_layouts);
                let program_ir = compiler.compile(&program);

                for (chunk, _, _) in program_ir.functions.values() {
                    total_ir_instructions += chunk.instructions.len();
                }

                for test_name in test_functions {
                    print!("test {} ... ", test_name);
                    
                    if let Some((chunk, _, _)) = program_ir.functions.get(&test_name) {
                        let mut test_ir = program_ir.clone();
                        test_ir.main_chunk = chunk.clone();
                        
                        let mut vm = VM::new();
                        let caps = meridian_stdlib::RuntimeCapabilities {
                            allow_fs: *allow_fs || *allow_all,
                            allow_net: *allow_net || *allow_all,
                            allow_run: *allow_run || *allow_all,
                            allow_ffi: *allow_ffi || *allow_all,
                        };
                        meridian_stdlib::register_with_capabilities(&mut vm, caps);
                        let result = vm.run(&test_ir);

                        for (func, ips) in vm.coverage {
                            all_coverage.entry(func).or_insert_with(HashSet::new).extend(ips);
                        }

                        match result {
                            Ok(_) => {
                                println!("ok");
                                passed += 1;
                            }
                            Err(e) => {
                                println!("FAILED");
                                println!("  Runtime Error: {}", e.message);
                                println!("  Stack Trace:");
                                for (func, ip) in e.stack_trace {
                                    println!("    at {} (ip: {})", func, ip);
                                }
                                failed += 1;
                            }
                        }
                    } else {
                        println!("FAILED (not found in IR)");
                        failed += 1;
                    }
                }
            }

            println!("\ntest result: {}. {} passed; {} failed", 
                if failed == 0 { "ok" } else { "FAILED" }, 
                passed, 
                failed
            );

            // Coverage Report
            if total_ir_instructions > 0 {
                let mut hit_instructions = 0;
                for ips in all_coverage.values() {
                    hit_instructions += ips.len();
                }
                let coverage_pct = (hit_instructions as f64 / total_ir_instructions as f64) * 100.0;
                println!("Coverage: {:.2}% ({} / {} instructions hit)", coverage_pct, hit_instructions, total_ir_instructions);
            }

            if failed > 0 {
                std::process::exit(1);
            }
        }

    }
}

fn scaffold_project(name: &str) -> Result<(), String> {
    if !resolver::registry::is_valid_package_name(name) {
        return Err("Invalid project name (use alphanumeric, '-', or '_')".to_string());
    }
    let root = Path::new(name);
    if root.exists() {
        return Err(format!("Directory '{}' already exists", name));
    }
    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).map_err(|e| e.to_string())?;

    let manifest = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\n\n[dependencies]\n",
        name
    );
    fs::write(root.join("Meridian.toml"), manifest).map_err(|e| e.to_string())?;
    fs::write(
        src_dir.join("main.mer"),
        "fn main() {\n    print \"Hello from Meridian!\";\n}\n\nmain();\n",
    )
    .map_err(|e| e.to_string())?;
    fs::write(root.join(".gitignore"), "target/\n*.o\nmeridian_runtime.c\n")
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn run_repl() {
    use std::io::{self, Write};
    println!("Meridian v0.1.0 REPL (type :help for commands, :quit to exit)");
    let mut history = String::new();
    let stdin = io::stdin();
    let mut line = String::new();

    loop {
        print!("meridian> ");
        let _ = io::stdout().flush();
        line.clear();
        match stdin.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                eprintln!("Read error: {}", e);
                break;
            }
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed {
            ":quit" | ":exit" => break,
            ":clear" => {
                history.clear();
                println!("Session cleared.");
                continue;
            }
            ":help" => {
                println!("Commands: :help, :clear, :quit, :exit");
                continue;
            }
            _ => {}
        }

        let mut candidate = history.clone();
        candidate.push_str(trimmed);
        candidate.push('\n');

        let mut parser = Parser::new(Lexer::new(&candidate));
        let mut program = parser.parse_program();
        if !parser.diagnostics.is_empty() {
            print_diagnostics(&parser.diagnostics, false);
            continue;
        }

        let mut analyzer = SemanticAnalyzer::new();
        analyzer.analyze_program(&program);
        if !analyzer.diagnostics.is_empty() {
            print_diagnostics(&analyzer.diagnostics, false);
            continue;
        }

        program.statements.extend(analyzer.get_monomorphized_statements());
        let struct_layouts = analyzer.get_struct_layouts();
        let enum_layouts = analyzer.get_enum_layouts();
        let compiler = Compiler::new(
            analyzer.type_map,
            analyzer.resolved_names,
            analyzer.auto_borrows,
            struct_layouts,
            enum_layouts,
        );
        let program_ir = compiler.compile(&program);
        let mut vm = VM::new();
        meridian_stdlib::register_all(&mut vm);
        match vm.run(&program_ir) {
            Ok(()) => {
                if trimmed.starts_with("let ")
                    || trimmed.starts_with("fn ")
                    || trimmed.starts_with("struct ")
                    || trimmed.starts_with("enum ")
                {
                    history = candidate;
                }
            }
            Err(e) => eprintln!("Runtime Error: {}", e.message),
        }
    }
}

fn link_aot_executable(
    obj_path: &std::path::Path,
    c_runtime_path: &std::path::Path,
    runtime_lib: Option<&std::path::Path>,
    bin_path: &std::path::Path,
) -> bool {
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &["clang", "gcc", "cc", "cl"]
    } else {
        &["cc", "clang", "gcc"]
    };

    for &linker in candidates {
        let mut cmd = std::process::Command::new(linker);
        if linker == "cl" {
            cmd.arg("/nologo")
                .arg(format!("/Fe:{}", bin_path.display()))
                .arg(obj_path)
                .arg(c_runtime_path);
            if let Some(lib) = runtime_lib {
                cmd.arg(lib)
                    .arg("/link")
                    .arg("ws2_32.lib")
                    .arg("userenv.lib")
                    .arg("bcrypt.lib")
                    .arg("advapi32.lib");
            }
        } else {
            cmd.arg(obj_path).arg(c_runtime_path);
            if let Some(lib) = runtime_lib {
                cmd.arg(lib);
                if cfg!(target_os = "windows") {
                    cmd.args(["-lws2_32", "-luserenv", "-lbcrypt", "-ladvapi32"]);
                } else if cfg!(target_os = "linux") {
                    cmd.args(["-lm", "-ldl", "-lpthread"]);
                }
            }
            cmd.arg("-o").arg(bin_path);
        }

        match cmd.status() {
            Ok(status) => return status.success(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => return false,
        }
    }
    eprintln!(
        "Error: No C linker found (tried {}). Install clang, gcc, or MSVC Build Tools.",
        candidates.join(", ")
    );
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scaffold_project_creates_mer_layout() {
        let tmp = std::env::temp_dir().join("meridian_new_test_proj");
        let _ = fs::remove_dir_all(&tmp);
        let prev = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::temp_dir()).unwrap();
        let res = scaffold_project("meridian_new_test_proj");
        std::env::set_current_dir(prev).unwrap();

        assert!(res.is_ok(), "scaffold failed: {:?}", res);
        assert!(tmp.join("Meridian.toml").exists());
        assert!(tmp.join("src").join("main.mer").exists());
        let _ = fs::remove_dir_all(&tmp);
    }
}
