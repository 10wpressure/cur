use serde_json::Value;
use std::{fs, path::Path, process::Command};

pub fn download(url: &str, timeout: u32) -> Option<Value> {
    let out = Command::new("curl")
        .args([
            "-qfsS",
            "--compressed",
            "--max-time",
            &timeout.to_string(),
            "--max-filesize",
            "8388608",
            url,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

pub fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}
