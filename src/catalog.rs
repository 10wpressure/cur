use crate::{Asset, download, save};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fs, io, path::Path, thread};

const DAY: u64 = 86400;
const FIAT_URL: &str = "https://api.frankfurter.dev/v2/currencies";
const COIN_URL: &str = "https://api.coinpaprika.com/v1/tickers?quotes=USD";

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    aliases: BTreeMap<String, String>,
    overrides: BTreeMap<String, String>,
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

#[derive(Serialize, Deserialize)]
struct Entry {
    symbol: String,
    id: String,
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
            !e.id.is_empty()
                && e.id.len() <= 200
                && e.id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        } else {
            e.symbol.len() == 3
                && e.symbol.bytes().all(|c| c.is_ascii_uppercase())
                && e.id.strip_prefix("fiat:") == Some(&e.symbol)
        }
    })
}

fn load(
    dir: &Path,
    coins: bool,
    now: u64,
    force: bool,
    fetch: impl FnOnce(&str) -> Option<Value>,
) -> Result<(Vec<Entry>, bool), String> {
    let (file, url) = if coins {
        ("coins.json", COIN_URL)
    } else {
        ("currencies.json", FIAT_URL)
    };
    let path = dir.join(file);
    let cached = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<(u64, Vec<Entry>)>(&b).ok())
        .filter(|(time, entries)| *time <= now && valid(entries, coins));
    let fallback = match cached {
        Some((time, rows)) if !force && now - time < DAY => return Ok((rows, false)),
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
    save(&path, &serde_json::to_vec(&(now, &rows)).unwrap()).map_err(|e| format!("{file}: {e}"))?;
    Ok((rows, false))
}

#[derive(Default)]
pub struct Catalog {
    config: Config,
    pub entries: BTreeMap<String, Vec<String>>,
    pub stale: bool,
}

impl Catalog {
    pub fn open(dir: &Path, now: u64, force: bool, config: Config) -> Result<Self, String> {
        let (fiat, coins) = thread::scope(|s| {
            let coins = s.spawn(|| load(dir, true, now, force, download));
            let fiat = load(dir, false, now, force, download);
            (fiat, coins.join().unwrap())
        });
        let mut result = Self {
            config,
            ..Self::default()
        };
        for (rows, stale) in [fiat?, coins?] {
            result.stale |= stale;
            for e in rows {
                result.entries.entry(e.symbol).or_default().push(e.id);
            }
        }
        Ok(result)
    }

    pub fn resolve(&self, input: &str) -> Result<Asset<'_>, String> {
        let mut code = input.to_owned();
        let mut hops = 0;
        while let Some(next) = self.config.aliases.get(&code) {
            if hops == self.config.aliases.len() {
                return Err(format!("config.toml: alias cycle for {input}"));
            }
            code = next.to_ascii_uppercase();
            hops += 1;
        }
        let ids = self
            .entries
            .get(&code)
            .ok_or_else(|| format!("Unknown symbol: {code}"))?;
        let id = match self.config.overrides.get(&code) {
            Some(id) if ids.contains(id) => id,
            Some(id) => return Err(format!("config.toml: {id} not found for {code}")),
            None if ids.len() == 1 => &ids[0],
            None => {
                return Err(format!("Ambiguous symbol {code}. Run cur search {code}"));
            }
        };
        Ok(match id.strip_prefix("fiat:") {
            Some(code) => Asset::Fiat(code),
            None => Asset::Coin(id),
        })
    }

    pub fn list(&self, search: Option<&str>) -> String {
        let mut lines = Vec::new();
        for (symbol, ids) in &self.entries {
            let found = match search {
                Some(q) => {
                    symbol.contains(q) || ids.iter().any(|id| id.to_ascii_uppercase().contains(q))
                }
                None => ids.len() > 1,
            };
            if found {
                let mut line = format!("{symbol}: {}", ids.join(", "));
                if let Some(id) = self.config.overrides.get(symbol) {
                    line.push_str(&format!("  [override: {id}]"));
                }
                if search == Some(symbol) {
                    lines.insert(0, line)
                } else {
                    lines.push(line)
                }
            }
        }
        if let Some(q) = search
            && let Some(target) = self.config.aliases.get(q)
        {
            let selected = match self.resolve(q) {
                Ok(Asset::Coin(id)) => id.to_owned(),
                Ok(Asset::Fiat(code)) => format!("fiat:{code}"),
                Err(msg) => msg,
            };
            lines.insert(0, format!("{q} = {target}  [alias: {selected}]"));
        }
        if lines.is_empty() {
            "No matches".into()
        } else {
            lines.join("\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn refresh_reuses_valid_cache_and_rejects_bad_updates() {
        let dir = std::env::temp_dir().join(format!("cur-refresh-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let sample = || json!([{"symbol":"abc", "id":"abc-first"}]);
        assert!(load(&dir, true, 0, false, |_| None).is_err());
        load(&dir, true, 0, false, |_| Some(sample())).unwrap();
        let (old, stale) = load(&dir, true, DAY - 1, false, |_| panic!("cache hit")).unwrap();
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
            let (old, stale) = load(&dir, true, DAY, false, |_| bad).unwrap();
            assert!(stale);
            assert_eq!(old[0].id, "abc-first");
            assert_eq!(fs::read(&path).unwrap(), original);
        }
        let (new, stale) = load(&dir, true, DAY, false, |_| {
            Some(json!([{"symbol":"NEW","id":"new-coin"}]))
        })
        .unwrap();
        assert!(!stale);
        assert_eq!(new[0].symbol, "NEW");
        let (forced, _) = load(&dir, true, DAY + 1, true, |_| Some(sample())).unwrap();
        assert_eq!(forced[0].symbol, "ABC");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resolves_aliases_and_conflicts_from_toml() {
        let dir = std::env::temp_dir().join(format!("cur-mapping-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("config.toml");
        load(&dir, false, 0, false, |_| {
            Some(json!([
                {"type":"currency","iso_code":"USD"},{"type":"currency","iso_code":"RON"},
                {"type":"crypto","iso_code":"BTC"},{"type":"metal","iso_code":"XAU"}
            ]))
        })
        .unwrap();
        load(&dir, true, 0, false, |_| {
            Some(json!([
                {"symbol":"SOL","id":"sol-other"},{"symbol":"SOL","id":"sol-solana"},
                {"symbol":"RON","id":"ron-ronin-token"},{"symbol":"BTC","id":"btc-bitcoin"}
            ]))
        })
        .unwrap();
        let read = || Catalog::open(&dir, 1, false, Config::read(&file).unwrap()).unwrap();
        let catalog = read();
        assert!(catalog.resolve("RON").is_err());
        assert!(
            catalog
                .resolve("SOL")
                .unwrap_err()
                .contains("cur search SOL")
        );
        assert_eq!(catalog.resolve("BTC"), Ok(Asset::Coin("btc-bitcoin")));
        assert_eq!(catalog.resolve("XAU"), Ok(Asset::Fiat("XAU")));
        assert_eq!(catalog.list(None).lines().count(), 2);

        fs::write(&file, include_str!("../config.example.toml")).unwrap();
        let catalog = read();
        assert_eq!(catalog.resolve("XBT"), Ok(Asset::Coin("btc-bitcoin")));
        assert_eq!(catalog.resolve("SOL"), Ok(Asset::Coin("sol-solana")));
        assert_eq!(catalog.resolve("RON"), Ok(Asset::Fiat("RON")));
        assert!(catalog.list(Some("XBT")).contains("btc-bitcoin"));
        assert!(catalog.list(Some("SOL")).contains("sol-other, sol-solana"));
        let custom = "[aliases]\nS = 'SOL'\nA = 'B'\nB = 'A'\n[overrides]\nSOL = 'sol-other'\nBTC = 'missing'";
        fs::write(&file, custom).unwrap();
        let catalog = read();
        assert_eq!(catalog.resolve("S"), Ok(Asset::Coin("sol-other")));
        assert!(catalog.resolve("A").unwrap_err().contains("alias cycle"));
        assert!(catalog.resolve("BTC").is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), custom);
        fs::write(&file, "[aliase]").unwrap();
        assert!(Config::read(&file).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
