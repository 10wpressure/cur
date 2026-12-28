use super::Catalog;
use crate::{
    config::Config,
    io::{download, save},
    providers::{Provider, coingecko, coinpaprika, frankfurter, valid_id},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path, thread};

#[derive(Serialize, Deserialize)]
pub(super) struct Entry {
    symbol: String,
    id: String,
}

impl Catalog {
    pub fn open(dir: &Path, now: u64, force: bool, config: Config) -> Result<Self, String> {
        let fetch = |url: &str| download(url, config.network.timeout);
        let ttl = config.cache.catalog_ttl;
        let (fiat, coins) = thread::scope(|s| {
            let coins = s.spawn(|| load(dir, true, now, force, ttl, fetch));
            let fiat = load(dir, false, now, force, ttl, fetch);
            (fiat, coins.join().unwrap())
        });
        let mut result = Self {
            config,
            incomplete: fiat.is_err() || coins.is_err(),
            ..Self::default()
        };
        // Only explicitly pinned assets with an exact cross-provider mapping
        // can be identified when the main coin catalog has never loaded.
        if coins.is_err()
            && result
                .config
                .providers
                .crypto
                .contains(&Provider::CoinGecko)
        {
            for (symbol, id) in &result.config.overrides {
                if coingecko::known_pair(symbol, id) {
                    result.entries.insert(symbol.clone(), vec![id.clone()]);
                }
            }
        }
        if result.entries.is_empty()
            && let (Err(a), Err(b)) = (&fiat, &coins)
        {
            return Err(format!("{a}. {b}"));
        }
        if force {
            if let Err(e) = &fiat {
                return Err(e.clone());
            }
            if let Err(e) = &coins {
                return Err(e.clone());
            }
        }
        // All prices use USD as their base, even without a fiat catalog.
        if fiat.is_err() {
            result.entries.insert("USD".into(), vec!["fiat:USD".into()]);
        }
        for (name, loaded) in [("fiat", fiat), ("crypto", coins)] {
            let Ok((rows, stale)) = loaded else {
                result.warnings.push(format!("{name} catalog unavailable"));
                continue;
            };
            if stale {
                result.warnings.push(format!("using stale {name} catalog"));
            }
            for e in rows {
                result.entries.entry(e.symbol).or_default().push(e.id);
            }
        }
        if force && !result.warnings.is_empty() {
            return Err(format!(
                "Catalog refresh incomplete: {}",
                result.warnings.join(", ")
            ));
        }
        Ok(result)
    }
}

fn parse(data: &Value, coins: bool) -> Option<Vec<Entry>> {
    let mut entries = Vec::new();
    for row in data.as_array()? {
        if coins {
            entries.push(Entry {
                symbol: row["symbol"].as_str()?.to_ascii_uppercase(),
                id: row["id"].as_str()?.to_owned(),
            });
        } else if matches!(row["type"].as_str()?, "currency" | "metal") {
            let code = row["iso_code"].as_str()?;
            entries.push(Entry {
                symbol: code.to_owned(),
                id: format!("fiat:{code}"),
            });
        }
    }
    Some(entries)
}

// IDs become both URL segments and cache filenames. Check cached data too.
fn valid(rows: &[Entry], coins: bool) -> bool {
    if rows.is_empty() || (!coins && !rows.iter().any(|e| e.symbol == "USD")) {
        return false;
    }
    rows.iter().all(|e| {
        if e.symbol.is_empty() || e.symbol.chars().any(char::is_control) {
            return false;
        }
        if coins {
            valid_id(&e.id)
        } else {
            e.symbol.len() == 3
                && e.symbol.bytes().all(|c| c.is_ascii_uppercase())
                && e.id.strip_prefix("fiat:") == Some(&e.symbol)
        }
    })
}

pub(super) fn load(
    dir: &Path,
    coins: bool,
    now: u64,
    force: bool,
    ttl: u64,
    fetch: impl FnOnce(&str) -> Option<Value>,
) -> Result<(Vec<Entry>, bool), String> {
    let (file, url) = if coins {
        ("coins.json", coinpaprika::CATALOG)
    } else {
        ("currencies.json", frankfurter::CATALOG)
    };
    let path = dir.join(file);
    let cached = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<(u64, Vec<Entry>)>(&b).ok())
        .filter(|(time, entries)| *time <= now && valid(entries, coins));
    let fallback = match cached {
        Some((time, rows)) if !force && now - time < ttl => return Ok((rows, false)),
        other => other,
    };
    let Some(rows) = fetch(url)
        .and_then(|data| parse(&data, coins))
        .filter(|rows| valid(rows, coins))
    else {
        return fallback
            .map(|(_, rows)| (rows, true))
            .ok_or_else(|| format!("No live or cached catalog for {file}"));
    };
    if let Err(err) = save(&path, &serde_json::to_vec(&(now, &rows)).unwrap()) {
        eprintln!("Could not cache {file}: {err}");
        if force {
            return Err(format!("{file}: {err}"));
        }
    }
    Ok((rows, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    const TTL: u64 = 37;
    use serde_json::json;

    #[test]
    fn refresh_reuses_valid_cache_and_rejects_bad_updates() {
        let dir = std::env::temp_dir().join(format!("cur-refresh-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let sample = || json!([{"symbol":"abc", "id":"abc-first"}]);
        assert!(load(&dir, true, 0, false, TTL, |_| None).is_err());
        load(&dir, true, 0, false, TTL, |_| Some(sample())).unwrap();
        let (old, stale) = load(&dir, true, TTL - 1, false, TTL, |_| panic!("cache hit")).unwrap();
        assert_eq!(old[0].symbol, "ABC");
        assert!(!stale);
        let path = dir.join("coins.json");
        let original = fs::read(&path).unwrap();
        for bad in [
            None,
            Some(json!([])),
            Some(json!([{}])),
            Some(json!([{"symbol":"ABC","id":"../bad"}])),
        ] {
            let (old, stale) = load(&dir, true, TTL, false, TTL, |_| bad).unwrap();
            assert!(stale);
            assert_eq!(old[0].id, "abc-first");
            assert_eq!(fs::read(&path).unwrap(), original);
        }
        let (new, stale) = load(&dir, true, TTL, false, TTL, |_| {
            Some(json!([{"symbol":"NEW","id":"new-coin"}]))
        })
        .unwrap();
        assert!(!stale);
        assert_eq!(new[0].symbol, "NEW");
        let (forced, _) = load(&dir, true, TTL + 1, true, TTL, |_| Some(sample())).unwrap();
        assert_eq!(forced[0].symbol, "ABC");
        fs::remove_dir_all(dir).unwrap();
    }
}
