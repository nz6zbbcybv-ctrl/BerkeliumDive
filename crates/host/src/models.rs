//! Finds models already on this computer, including ones downloaded by Ollama
//! or LM Studio. The files are read directly. Neither app needs to be running,
//! and cloud models can't be picked because they have no file.

use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize)]
pub struct Model {
    pub name: String,
    pub path: PathBuf,
    pub gigabytes: f32,
}

/// Families that follow the instructions well in our own tests come first.
const FAMILIES: &[&str] = &["qwen3moe", "qwen3", "qwen2", "gemma4", "gemma3", "llama"];

/// Usable models, best first for a computer with this much memory.
pub fn find() -> Vec<Model> {
    let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default());
    let mut found: Vec<(usize, Model)> = Vec::new();
    let mut add = |name: String, path: PathBuf| {
        let Ok(meta) = fs::metadata(&path) else { return };
        let gigabytes = meta.len() as f32 / 1e9;
        // Under 2 GB they lose track of the task. Over half of memory, everything slows down.
        if gigabytes < 2. || gigabytes > memory_gb() * 0.5 || found.iter().any(|(_, m)| m.path == path) {
            return;
        }
        if let Some(rank) = family(&path).and_then(|f| FAMILIES.iter().position(|x| *x == f)) {
            // One that can also see comes first, if it is large enough to rely on.
            let rank = if gigabytes > 10. && vision_for(&path).is_some() { 0 } else { rank + 1 };
            found.push((rank, Model { name, path, gigabytes }));
        }
    };

    let ollama = home.join(".ollama/models");
    for file in walk(&ollama.join("manifests"), 5) {
        let Some(json) = fs::read(&file).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { continue };
        let digest = json["layers"].as_array().into_iter().flatten().find(|l| l["mediaType"] == "application/vnd.ollama.image.model");
        let Some(digest) = digest.and_then(|l| l["digest"].as_str()) else { continue };
        let part = |p: Option<&Path>| p.and_then(Path::file_name).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        add(format!("{}:{}", part(file.parent()), part(Some(&file))), ollama.join("blobs").join(digest.replace(':', "-")));
    }
    for dir in [berkelium_core::log::folder().join("models"), home.join(".lmstudio/models"), home.join(".cache/lm-studio/models")] {
        for file in walk(&dir, 4) {
            let name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if file.extension().is_some_and(|e| e == "gguf") && !name.contains("mmproj") {
                add(name, file);
            }
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.gigabytes.total_cmp(&a.1.gigabytes)));
    found.into_iter().map(|(_, m)| m).collect()
}

/// The second file that lets a model look at pictures, if it is next to the
/// model and for the same size of it: "gemma-4-26B-it-mmproj.gguf".
pub fn vision_for(model: &Path) -> Option<PathBuf> {
    let size = |p: &Path| {
        let name = p.file_stem()?.to_string_lossy().to_lowercase();
        name.split(['-', '_', '.']).find(|t| t.ends_with('b') && t.trim_start_matches('e')[..].trim_end_matches('b').parse::<f32>().is_ok()).map(str::to_string)
    };
    let want = size(model)?;
    walk(model.parent()?, 0).into_iter().find(|p| p.extension().is_some_and(|e| e == "gguf") && p.to_string_lossy().contains("mmproj") && size(p).as_ref() == Some(&want))
}

fn walk(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut out = vec![];
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() && depth > 0 {
            out.extend(walk(&path, depth - 1));
        } else if path.is_file() {
            out.push(path);
        }
    }
    out
}

/// Reads the model family from the start of the file.
fn family(path: &Path) -> Option<String> {
    let mut head = vec![0; 65536];
    let n = fs::File::open(path).ok()?.read(&mut head).ok()?;
    parse_family(&head[..n])
}

fn parse_family(head: &[u8]) -> Option<String> {
    const KEY: &[u8] = b"general.architecture";
    if !head.starts_with(b"GGUF") {
        return None;
    }
    // Key, then a 4-byte type, an 8-byte length and the text.
    let at = head.windows(KEY.len()).position(|w| w == KEY)? + KEY.len() + 4;
    let len = u64::from_le_bytes(head.get(at..at + 8)?.try_into().ok()?) as usize;
    let text = head.get(at + 8..(at + 8).checked_add(len)?)?;
    String::from_utf8(text.to_vec()).ok()
}

pub fn memory_gb() -> f32 {
    #[cfg(unix)]
    unsafe {
        (libc::sysconf(libc::_SC_PHYS_PAGES) as f64 * libc::sysconf(libc::_SC_PAGESIZE) as f64 / (1u64 << 30) as f64) as f32
    }
    #[cfg(not(unix))]
    16.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_family_and_survives_damage() {
        let mut f = b"GGUF....general.architecture".to_vec();
        f.extend(8u32.to_le_bytes());
        f.extend(5u64.to_le_bytes());
        f.extend(b"qwen3");
        assert_eq!(parse_family(&f).as_deref(), Some("qwen3"));
        assert_eq!(parse_family(&f[..f.len() - 2]), None);
        let n = f.len();
        f[n - 13..n - 5].fill(0xff);
        assert_eq!(parse_family(&f), None);
        assert_eq!(parse_family(b"PNG"), None);
    }
}
