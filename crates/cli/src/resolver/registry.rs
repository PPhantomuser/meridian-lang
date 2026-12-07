use std::path::{Path, PathBuf};
use std::fs::{self, File};
use std::io::{self, Write};
use serde::{Deserialize, Serialize};
use sha2::{Sha256, Digest};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RegistryIndex {
    pub name: String,
    pub versions: Vec<RegistryVersion>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct RegistryVersion {
    pub version: String,
    pub source: String, // e.g., git repository URL
    pub checksum: String, // commit hash or similar checksum
    pub dependencies: Option<HashMap<String, String>>,
}

pub fn get_registry_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let reg_dir = PathBuf::from(home).join(".meridian").join("registry");
    fs::create_dir_all(&reg_dir).unwrap();
    reg_dir
}

pub fn get_index_dir() -> PathBuf {
    let dir = get_registry_dir().join("index");
    fs::create_dir_all(&dir).unwrap();
    dir
}

// Generates the JSON file that a user should submit to the central registry.
pub fn generate_publish_payload(
    pkg_name: &str,
    version: &str,
    source: &str,
    commit_hash: &str,
    deps: Option<HashMap<String, String>>,
) -> Result<String, String> {
    let mut index = RegistryIndex {
        name: pkg_name.to_string(),
        versions: vec![],
    };
    
    // We only generate for this specific version to show the user what to append or create
    index.versions.push(RegistryVersion {
        version: version.to_string(),
        source: source.to_string(),
        checksum: commit_hash.to_string(),
        dependencies: deps,
    });
    
    serde_json::to_string_pretty(&index).map_err(|e| e.to_string())
}

pub fn is_valid_package_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn get_package_index(pkg_name: &str) -> Option<RegistryIndex> {
    if !is_valid_package_name(pkg_name) {
        return None;
    }
    let index_file = get_index_dir().join(format!("{}.json", pkg_name));
    
    // Fetch from meridian-lang/registry using GitHub raw content API
    let registry_base = std::env::var("MERIDIAN_REGISTRY_URL")
        .unwrap_or_else(|_| "https://raw.githubusercontent.com/meridian-lang-org/registry/main".to_string());
    let url = format!("{}/index/{}.json", registry_base, pkg_name);
    
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(10))
        .build();
    if let Ok(response) = agent.get(&url).call() {
        if let Ok(content) = response.into_string() {
            if let Ok(index) = serde_json::from_str::<RegistryIndex>(&content) {
                // Cache it locally
                let _ = fs::write(&index_file, &content);
                return Some(index);
            }
        }
    }
    
    // Fallback to cache if network fails or package not found online
    if index_file.exists() {
        let content = fs::read_to_string(&index_file).ok()?;
        serde_json::from_str(&content).ok()
    } else {
        None
    }
}

pub fn get_credentials_path() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    let dir = PathBuf::from(home).join(".meridian");
    let _ = fs::create_dir_all(&dir);
    dir.join("credentials.json")
}

pub fn save_credentials_token(token: &str) -> Result<PathBuf, String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err("Registry token cannot be empty".to_string());
    }
    let path = get_credentials_path();
    let payload = serde_json::json!({ "token": trimmed });
    fs::write(&path, serde_json::to_string_pretty(&payload).unwrap())
        .map_err(|e| format!("Failed to save credentials: {}", e))?;
    Ok(path)
}

pub fn load_credentials_token() -> Option<String> {
    if let Ok(tok) = std::env::var("MERIDIAN_REGISTRY_TOKEN") {
        if !tok.trim().is_empty() {
            return Some(tok.trim().to_string());
        }
    }
    let path = get_credentials_path();
    let raw = fs::read_to_string(path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    val.get("token").and_then(|v| v.as_str()).map(|s| s.to_string())
}

pub fn publish_to_registry(
    api_base: &str,
    token: &str,
    pkg_name: &str,
    payload_json: &str,
) -> Result<String, String> {
    if !is_valid_package_name(pkg_name) {
        return Err(format!("Invalid package name '{}'", pkg_name));
    }
    let url = format!("{}/api/v1/packages/{}", api_base.trim_end_matches('/'), pkg_name);
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(10))
        .build();
    let resp = agent
        .post(&url)
        .set("Authorization", &format!("Bearer {}", token))
        .set("Content-Type", "application/json")
        .send_string(payload_json)
        .map_err(|e| format!("Registry publish failed: {}", e))?;
    let body = resp.into_string().unwrap_or_default();
    let index_file = get_index_dir().join(format!("{}.json", pkg_name));
    let _ = fs::write(index_file, payload_json);
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_valid_package_name_blocks_traversal() {
        assert!(is_valid_package_name("meridian-core"));
        assert!(is_valid_package_name("my_pkg_2"));
        assert!(!is_valid_package_name("../secret"));
        assert!(!is_valid_package_name("foo/bar"));
        assert!(!is_valid_package_name(""));
    }

    #[test]
    fn test_publish_to_registry_sends_auth_and_payload() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let resp = "HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\n{\"ok\":true}";
            stream.write_all(resp.as_bytes()).unwrap();
            req
        });

        let payload = generate_publish_payload("demo-pkg", "0.3.1", "https://example.com/demo", "abc123", None).unwrap();
        let api_base = format!("http://{}", addr);
        let res = publish_to_registry(&api_base, "tok_secret_123", "demo-pkg", &payload).unwrap();
        assert_eq!(res, "{\"ok\":true}");

        let raw_req = handle.join().unwrap();
        assert!(raw_req.contains("POST /api/v1/packages/demo-pkg"));
        assert!(raw_req.to_ascii_lowercase().contains("authorization: bearer tok_secret_123"));
        assert!(raw_req.contains("demo-pkg"));
    }
}
