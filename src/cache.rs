use crate::config::Config;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn cache_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("cache")
}

fn generate_short_id(content: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut hash: u64 = 0xcbf29ce484222325 ^ nanos ^ seq.wrapping_mul(0x9e3779b97f4a7c15);
    for &b in content.as_bytes().iter().take(256) {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{:08x}", (hash ^ (hash >> 32)) as u32)
}

pub fn save_raw(data_dir: &Path, content: &str, cfg: &Config) -> io::Result<String> {
    let dir = cache_dir(data_dir);
    fs::create_dir_all(&dir)?;

    let mut id = generate_short_id(content);
    let mut path = dir.join(format!("{id}.txt"));
    if path.exists() {
        id = generate_short_id(&format!("{content}{}", COUNTER.fetch_add(1, Ordering::Relaxed)));
        path = dir.join(format!("{id}.txt"));
    }

    fs::write(&path, content)?;
    let _ = prune_cache(&dir, cfg.max_cache_files, cfg.max_cache_bytes);
    Ok(id)
}

pub fn read_raw(data_dir: &Path, id: &str) -> io::Result<String> {
    let clean = id.trim();
    if clean.is_empty() || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid cache ID (expected hex string)",
        ));
    }
    let path = cache_dir(data_dir).join(format!("{clean}.txt"));
    fs::read_to_string(path)
}

pub fn list_recent(data_dir: &Path, limit: usize) -> io::Result<Vec<(String, u64)>> {
    let dir = cache_dir(data_dir);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut entries = collect_entries(&dir)?;
    entries.sort_by_key(|a| std::cmp::Reverse(a.modified));
    Ok(entries
        .into_iter()
        .take(limit)
        .map(|e| (e.id, e.size))
        .collect())
}

struct CacheEntryMeta {
    id: String,
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

fn collect_entries(dir: &Path) -> io::Result<Vec<CacheEntryMeta>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("txt") {
            continue;
        }
        let meta = entry.metadata()?;
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if !id.is_empty() {
            out.push(CacheEntryMeta {
                id,
                path,
                size: meta.len(),
                modified,
            });
        }
    }
    Ok(out)
}

fn prune_cache(dir: &Path, max_files: usize, max_bytes: u64) -> io::Result<()> {
    let mut entries = collect_entries(dir)?;
    let mut total_bytes: u64 = entries.iter().map(|e| e.size).sum();

    if entries.len() <= max_files && total_bytes <= max_bytes {
        return Ok(());
    }

    // Oldest first
    entries.sort_by_key(|a| a.modified);
    let mut remaining = entries.len();
    for entry in entries {
        if remaining <= max_files && total_bytes <= max_bytes {
            break;
        }
        if fs::remove_file(&entry.path).is_ok() {
            remaining = remaining.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(entry.size);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn save_read_and_prune_cache() {
        let tmp = env::temp_dir().join(format!("ecollm_cache_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let cfg = Config {
            max_cache_files: 2,
            ..Default::default()
        };

        let id1 = save_raw(&tmp, "first payload", &cfg).unwrap();
        let id2 = save_raw(&tmp, "second payload", &cfg).unwrap();
        let id3 = save_raw(&tmp, "third payload", &cfg).unwrap();

        assert_eq!(read_raw(&tmp, &id3).unwrap(), "third payload");
        let recent = list_recent(&tmp, 10).unwrap();
        assert!(recent.len() <= 2, "expected <= 2 files after pruning, got {}", recent.len());
        assert!(read_raw(&tmp, "../secret").is_err());
        let _ = (id1, id2);
        let _ = fs::remove_dir_all(&tmp);
    }
}
