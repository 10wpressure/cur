use serde::Deserialize;
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
};

fn xdg_dir(base: Option<PathBuf>, fallback: PathBuf) -> PathBuf {
    base.filter(|p| p.is_absolute())
        .unwrap_or(fallback)
        .join("cur")
}

pub fn config_file(home: &Path) -> PathBuf {
    xdg_dir(
        env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        home.join(".config"),
    )
    .join("config.toml")
}

pub fn cache_dir(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Caches/cur")
    } else {
        xdg_dir(
            env::var_os("XDG_CACHE_HOME").map(PathBuf::from),
            home.join(".cache"),
        )
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub aliases: BTreeMap<String, String>,
    pub overrides: BTreeMap<String, String>,
}

impl Config {
    pub fn read(path: &Path) -> Result<Self, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("config.toml: {e}")),
        };
        let config: Self = toml::from_str(&text).map_err(|e| format!("config.toml: {e}"))?;
        for key in config.aliases.keys().chain(config.overrides.keys()) {
            if key.is_empty()
                || key != &key.to_ascii_uppercase()
                || key.contains(char::is_whitespace)
            {
                return Err(format!(
                    "config.toml: expected an uppercase symbol, got {key}"
                ));
            }
        }
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_paths_require_an_absolute_base() {
        let fallback = PathBuf::from("/home/me/.config");
        for base in [None, Some("".into()), Some("relative".into())] {
            assert_eq!(xdg_dir(base, fallback.clone()), fallback.join("cur"));
        }
        assert_eq!(
            xdg_dir(Some("/custom".into()), fallback),
            Path::new("/custom/cur")
        );
    }
}
