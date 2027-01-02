use crate::providers::{Provider, coingecko, valid_id};
use serde::{Deserialize, Serialize};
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
    pub default_target: Option<String>,
    pub providers: Providers,
    pub coingecko: BTreeMap<String, String>,
    pub cache: Cache,
    pub network: Network,
    pub aliases: BTreeMap<String, String>,
    pub overrides: BTreeMap<String, String>,
}

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cache {
    pub crypto_ttl: u64,
    pub fiat_ttl: u64,
    pub catalog_ttl: u64,
}

impl Default for Cache {
    fn default() -> Self {
        Self {
            crypto_ttl: 300,
            fiat_ttl: 21600,
            catalog_ttl: 86400,
        }
    }
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Network {
    pub timeout: u32,
}

impl Default for Network {
    fn default() -> Self {
        Self { timeout: 2 }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Providers {
    pub crypto: Vec<Provider>,
    pub fiat: Vec<Provider>,
}

impl Default for Providers {
    fn default() -> Self {
        Self {
            crypto: vec![Provider::CoinPaprika, Provider::CoinGecko],
            fiat: vec![Provider::Frankfurter, Provider::Cbr, Provider::Ecb],
        }
    }
}

impl Config {
    pub fn read(path: &Path) -> Result<Self, String> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                include_str!("../config.example.toml").to_owned()
            }
            Err(e) => return Err(format!("config.toml: {e}")),
        };
        let mut config: Self = toml::from_str(&text).map_err(|e| format!("config.toml: {e}"))?;
        let crypto = &config.providers.crypto;
        if crypto.is_empty()
            || crypto.iter().enumerate().any(|(i, p)| {
                !matches!(p, Provider::CoinPaprika | Provider::CoinGecko) || crypto[..i].contains(p)
            })
        {
            return Err("config.toml: providers.crypto expects unique entries from coinpaprika and coingecko".into());
        }
        let fiat = &config.providers.fiat;
        if fiat.first() != Some(&Provider::Frankfurter)
            || fiat
                .iter()
                .enumerate()
                .skip(1)
                .any(|(i, p)| !matches!(p, Provider::Cbr | Provider::Ecb) || fiat[..i].contains(p))
        {
            return Err("config.toml: providers.fiat expects frankfurter first, optionally followed by cbr and ecb without duplicates".into());
        }
        if !config
            .coingecko
            .iter()
            .all(|(id, gecko)| valid_id(id) && valid_id(gecko))
        {
            return Err("config.toml: invalid provider ID in [coingecko]".into());
        }
        if crypto.contains(&Provider::CoinGecko) && !config.coingecko.is_empty() {
            coingecko::validate_mappings(&config.coingecko)?;
        }
        if config.network.timeout == 0 {
            return Err("config.toml: network.timeout must be positive".into());
        }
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
        // Older configs predate the PLN token. Never switch zlotys to crypto on a partial catalog.
        config
            .overrides
            .entry("PLN".into())
            .or_insert_with(|| "fiat:PLN".into());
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
