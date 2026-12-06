use std::path::{Path, PathBuf};
use std::process::Command;
use sha2::{Sha256, Digest};
use std::fs;

pub fn get_cache_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    let dir = PathBuf::from(home).join(".meridian").join("cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn hash_url(url: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn fetch_git(url: &str, rev: Option<&str>) -> Result<(PathBuf, String), String> {
    let cache_dir = get_cache_dir();
    let git_db_dir = cache_dir.join("git").join("db");
    let git_checkout_dir = cache_dir.join("git").join("checkouts");
    
    fs::create_dir_all(&git_db_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&git_checkout_dir).map_err(|e| e.to_string())?;

    let url_hash = hash_url(url);
    let repo_dir = git_db_dir.join(&url_hash);

    if !repo_dir.exists() {
        let status = Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .arg("clone")
            .arg("--bare")
            .arg("--")
            .arg(url)
            .arg(&repo_dir)
            .status()
            .map_err(|e| e.to_string())?;
            
        if !status.success() {
            let _ = fs::remove_dir_all(&repo_dir);
            return Err(format!("Failed to clone {}", url));
        }
    } else {
        // Fetch updates (branches and tags)
        let status = Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .current_dir(&repo_dir)
            .arg("fetch")
            .arg("origin")
            .arg("+refs/heads/*:refs/heads/*")
            .arg("+refs/tags/*:refs/tags/*")
            .status()
            .map_err(|e| e.to_string())?;
            
        if !status.success() {
            // Might be offline, continue with what we have
        }
    }

    let target_rev = rev.unwrap_or("HEAD");
    
    // Resolve rev to full commit hash to use as directory name and checksum
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(&repo_dir)
        .arg("rev-parse")
        .arg(target_rev)
        .output()
        .map_err(|e| e.to_string())?;
        
    if !output.status.success() {
        return Err(format!("Revision {} not found in {}", target_rev, url));
    }
    
    let commit_hash = String::from_utf8_lossy(&output.stdout).trim().to_string();
    
    let checkout_dir = git_checkout_dir.join(&url_hash).join(&commit_hash);
    
    if !checkout_dir.exists() {
        fs::create_dir_all(&checkout_dir).map_err(|e| e.to_string())?;
        
        let status = Command::new("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .current_dir(&repo_dir)
            .arg("--work-tree")
            .arg(&checkout_dir)
            .arg("checkout")
            .arg(&commit_hash)
            .arg("--")
            .arg(".")
            .status()
            .map_err(|e| e.to_string())?;
            
        if !status.success() {
            let _ = fs::remove_dir_all(&checkout_dir);
            return Err(format!("Failed to checkout {}", commit_hash));
        }
    }
    
    Ok((checkout_dir, commit_hash))
}

pub fn compute_dir_checksum(dir: &Path) -> Result<String, String> {
    let mut paths = Vec::new();
    collect_files_recursive(dir, &mut paths).map_err(|e| e.to_string())?;
    paths.sort();

    let mut hasher = Sha256::new();
    for p in paths {
        let rel = p.strip_prefix(dir).unwrap_or(&p);
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        hasher.update(rel_str.as_bytes());
        hasher.update([0u8]);
        let content = fs::read(&p).map_err(|e| e.to_string())?;
        hasher.update((content.len() as u64).to_le_bytes());
        hasher.update(&content);
    }
    
    Ok(hex::encode(hasher.finalize()))
}

fn collect_files_recursive(dir: &Path, paths: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if dir.is_dir() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_name() == ".git" {
                continue;
            }
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                collect_files_recursive(&path, paths)?;
            } else {
                paths.push(path);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_dir_checksum_avoids_boundary_collisions() {
        let base = std::env::temp_dir().join("meridian_checksum_test");
        let d1 = base.join("d1");
        let d2 = base.join("d2");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&d1).unwrap();
        fs::create_dir_all(&d2).unwrap();

        fs::write(d1.join("a"), b"bc").unwrap();
        fs::write(d2.join("ab"), b"c").unwrap();

        assert_ne!(
            compute_dir_checksum(&d1).unwrap(),
            compute_dir_checksum(&d2).unwrap()
        );
        let _ = fs::remove_dir_all(&base);
    }
}
