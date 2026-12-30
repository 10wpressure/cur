use serde_json::Value;
use std::{fs, path::Path, process::Command, time::Duration};

pub fn download(url: &str, timeout: u32) -> Option<Value> {
    serde_json::from_slice(&download_bytes(url, Duration::from_secs(timeout.into()))?).ok()
}

pub fn download_bytes(url: &str, timeout: Duration) -> Option<Vec<u8>> {
    // curl interprets a zero timeout as unlimited.
    if timeout.as_millis() == 0 {
        return None;
    }
    let out = Command::new("curl")
        .args([
            "-qfsS",
            "--compressed",
            "--max-time",
            &(timeout.as_millis() as f64 / 1000.).to_string(),
            "--max-filesize",
            "8388608",
            url,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(out.stdout)
}

pub fn read_cache<T: serde::de::DeserializeOwned>(path: &Path) -> std::io::Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

pub fn lock_cache(path: &Path) -> std::io::Result<fs::File> {
    fs::create_dir_all(path.parent().unwrap())?;
    // The snapshot itself is replaced by rename, so lock a stable sibling.
    let lock = fs::File::options()
        .create(true)
        .append(true)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    Ok(lock)
}

pub fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}
