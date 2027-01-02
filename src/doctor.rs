use crate::providers::coinpaprika::CREDIT;
use crate::{
    catalog::Catalog,
    config::{Cache, Config},
    providers::{Provider, fiat},
    rates,
};
use serde::Serialize;
use serde_json::json;
use std::{env, fs, io, path::Path};

#[derive(Serialize)]
struct CatalogStatus {
    status: &'static str,
    age_seconds: Option<u64>,
}

impl CatalogStatus {
    fn inspect(dir: &Path, coins: bool, now: u64, cache: Option<&Cache>) -> Self {
        let age = Catalog::cached_age(dir, coins, now);
        let status = match &age {
            Ok(None) => "missing",
            Err(e) if e.kind() == io::ErrorKind::InvalidData => "invalid",
            Err(_) => "unreadable",
            Ok(Some(age)) => match cache {
                None => "unknown",
                Some(c) if *age >= c.catalog_ttl => "stale",
                Some(_) => "fresh",
            },
        };
        Self {
            status,
            age_seconds: age.ok().flatten(),
        }
    }

    fn text(&self) -> String {
        match self.age_seconds {
            Some(age) => format!("{} ({age}s old)", self.status),
            None => self.status.into(),
        }
    }
}

#[derive(Default, Serialize)]
struct Quotes {
    fresh: usize,
    stale: usize,
    unknown: usize,
    errors: usize,
}

impl Quotes {
    fn count(&mut self, age: u64, recent: bool, ttl: Option<u64>) {
        match ttl {
            None => self.unknown += 1,
            Some(ttl) if age >= ttl || !recent => self.stale += 1,
            _ => self.fresh += 1,
        }
    }

    fn inspect(dir: &Path, now: u64, cache: Option<&Cache>) -> Self {
        let mut counts = Self::default();
        let files = match fs::read_dir(dir.join("rates")) {
            Ok(files) => files,
            Err(e) => {
                counts.errors = usize::from(e.kind() != io::ErrorKind::NotFound);
                return counts;
            }
        };
        for file in files {
            let Ok(file) = file else {
                counts.errors += 1;
                continue;
            };
            let path = file.path();
            let Some(name) = path
                .file_name()
                .and_then(|s| s.to_str())
                .and_then(|s| s.strip_suffix(".json"))
            else {
                continue;
            };
            if let Some(provider) = [Provider::Frankfurter, Provider::Cbr, Provider::Ecb]
                .into_iter()
                .find(|&p| path == dir.join(fiat::file(p)))
            {
                match fiat::read_snapshot(provider, dir, now) {
                    Ok((rows, rejected)) if !rows.is_empty() || rejected > 0 => {
                        counts.errors += rejected;
                        for rate in rows.values() {
                            counts.count(
                                now - rate.downloaded,
                                rate.recent(now),
                                cache.map(|c| c.fiat_ttl),
                            );
                        }
                    }
                    _ => counts.errors += 1,
                }
            } else if name.starts_with("fiat-") {
                match rates::read_price(&path, now) {
                    Some((_, age)) => counts.count(age, true, cache.map(|c| c.fiat_ttl)),
                    None => counts.errors += 1,
                }
            } else if name.starts_with("coin-") || name.starts_with("coingecko-") {
                match rates::cached_coin(&path, now) {
                    Ok(Some((age, recent))) => {
                        counts.count(age, recent, cache.map(|c| c.crypto_ttl))
                    }
                    _ => counts.errors += 1,
                }
            }
        }
        counts
    }
}

pub fn run(file: &Path, dir: &Path, now: u64, as_json: bool) -> Result<(String, bool), String> {
    let version = env!("CARGO_PKG_VERSION");
    let binary = env::current_exe().map_err(|e| e.to_string())?;
    let config = Config::read(file).ok();
    let source = match file.try_exists() {
        Ok(false) => "bundled",
        Ok(true) => "file",
        Err(_) => "unreadable",
    };
    let cache = config.as_ref().map(|c| &c.cache);
    let fiat = CatalogStatus::inspect(dir, false, now, cache);
    let crypto = CatalogStatus::inspect(dir, true, now, cache);
    let quotes = Quotes::inspect(dir, now, cache);
    let mut warnings = vec![];
    if config.is_none() {
        warnings.push(
            "Check config.toml permissions, TOML syntax and settings against config.example.toml",
        );
    }
    if let Some(symbol) = config.as_ref().and_then(|c| c.default_target.as_deref())
        && let Err(message) = crate::convert::validate_default(symbol)
    {
        warnings.push(message);
    }
    if quotes.errors > 0 {
        warnings.push("Check the rates cache for unreadable files or invalid quotes");
    }
    let ok = warnings.is_empty()
        && [&fiat, &crypto]
            .iter()
            .all(|c| !matches!(c.status, "invalid" | "unreadable"));
    let output = if as_json {
        json!({
            "command":"doctor","sources":[CREDIT],"version":version,"binary":binary,"config_path":file,"config_source":source,
            "cache_dir":dir,"providers":config.as_ref().map(|c|&c.providers),"cache":cache,
            "timeout_seconds":config.as_ref().map(|c|c.network.timeout),
            "catalogs":{"fiat":fiat,"crypto":crypto},"quotes":quotes,"ok":ok,"warnings":warnings,
        }).to_string()
    } else {
        let settings = match config {
            Some(c) => format!(
                "Fiat {:?} · Crypto {:?}\nTTL (s) catalogs {}, fiat {}, crypto {} · timeout {}s",
                c.providers.fiat,
                c.providers.crypto,
                c.cache.catalog_ttl,
                c.cache.fiat_ttl,
                c.cache.crypto_ttl,
                c.network.timeout
            ),
            None => "Settings unavailable".to_string(),
        };
        let mut report = format!(
            "cur {version} · {}\nConfig ({source}) {}\n{settings}\nCache {}\nFiat catalog {}\nCrypto catalog {}\nQuotes {} fresh, {} stale, {} unknown, {} errors\nCrypto catalog · {CREDIT}",
            binary.display(),
            file.display(),
            dir.display(),
            fiat.text(),
            crypto.text(),
            quotes.fresh,
            quotes.stale,
            quotes.unknown,
            quotes.errors
        );
        for warning in warnings {
            report.push('\n');
            report.push_str(warning);
        }
        report
    };
    Ok((output, ok))
}
