mod source;

use crate::{config::Config, rates::Asset};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Normal,
    Refresh,
    Offline,
}

#[derive(Default)]
pub struct Catalog {
    pub offline: bool,
    pub config: Config,
    pub entries: BTreeMap<String, Vec<String>>,
    pub warnings: Vec<String>,
    pub(crate) tickers: BTreeMap<String, (f64, u64)>,
    incomplete: bool,
}

impl Catalog {
    pub fn has_fiat(&self, code: &str) -> bool {
        self.entries
            .get(code)
            .is_some_and(|ids| ids.iter().any(|id| id.strip_prefix("fiat:") == Some(code)))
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
        if code == "TON" && !self.config.overrides.contains_key("TON") {
            return Err(
                "Ambiguous TON. Use GRAM for the former Toncoin or set TON = \"ton-tokamak-network\" under [overrides] for Tokamak Network. Run cur search ton"
                    .into(),
            );
        }
        let ids = self.entries.get(&code).ok_or_else(|| {
            if self.offline && self.incomplete {
                format!("Unknown symbol: {code}. {}", self.warnings.join(", "))
            } else {
                format!("Unknown symbol: {code}")
            }
        })?;
        let id = match self.config.overrides.get(&code) {
            Some(id) if ids.contains(id) => id,
            Some(id) => {
                return Err(format!(
                    "config.toml: {id} not found for {code}. Run cur search {code} and check [overrides]"
                ));
            }
            // shortcut: known fiat/coin collisions only, expand when new overlaps are confirmed.
            None if self.incomplete
                && matches!(
                    code.as_str(),
                    "BOB" | "ERN" | "LKR" | "MAD" | "MNT" | "RON" | "SCR" | "SOS" | "SYP"
                ) =>
            {
                return Err(format!(
                    "Ambiguous symbol {code} with incomplete catalogs. Run cur search {code} and set [overrides] in config.toml"
                ));
            }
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

    pub fn list(&self, search: Option<&str>) -> Listing<'_> {
        let mut matches = Vec::new();
        for (symbol, ids) in &self.entries {
            let found = match search {
                Some(q) => {
                    symbol.contains(q) || ids.iter().any(|id| id.to_ascii_uppercase().contains(q))
                }
                None => ids.len() > 1,
            };
            if found {
                let row = Match {
                    symbol,
                    ids,
                    override_id: self.config.overrides.get(symbol).map(String::as_str),
                };
                if search == Some(symbol) {
                    matches.insert(0, row)
                } else {
                    matches.push(row)
                }
            }
        }
        let alias = search.and_then(|q| {
            let (symbol, target) = self.config.aliases.get_key_value(q)?;
            let resolved = self.resolve(q).map(|asset| match asset {
                Asset::Coin(id) => id.to_owned(),
                Asset::Fiat(code) => format!("fiat:{code}"),
            });
            let (id, error) = match resolved {
                Ok(id) => (Some(id), None),
                Err(msg) => (None, Some(msg)),
            };
            Some(Alias {
                symbol,
                target,
                id,
                error,
            })
        });
        let credit = matches
            .iter()
            .any(|row| row.ids.iter().any(|id| !id.starts_with("fiat:")))
            .then_some(crate::providers::coinpaprika::CREDIT);
        Listing {
            matches,
            alias,
            credit,
        }
    }
}

#[derive(Serialize)]
struct Match<'a> {
    symbol: &'a str,
    ids: &'a [String],
    override_id: Option<&'a str>,
}

#[derive(Serialize)]
struct Alias<'a> {
    symbol: &'a str,
    target: &'a str,
    id: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct Listing<'a> {
    matches: Vec<Match<'a>>,
    alias: Option<Alias<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    credit: Option<&'static str>,
}

impl Listing<'_> {
    pub fn text(&self) -> String {
        let mut lines = Vec::new();
        if let Some(alias) = &self.alias {
            let selected = alias
                .id
                .as_deref()
                .or(alias.error.as_deref())
                .unwrap_or_default();
            lines.push(format!(
                "{} = {}  [alias: {selected}]",
                alias.symbol, alias.target
            ));
        }
        for row in &self.matches {
            let mut line = format!("{}: {}", row.symbol, row.ids.join(", "));
            if let Some(id) = row.override_id {
                line.push_str(&format!("  [override: {id}]"));
            }
            lines.push(line);
        }
        if let Some(credit) = self.credit {
            lines.push(credit.to_owned());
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
    use super::source::load;
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn resolves_aliases_and_conflicts_from_toml() {
        let dir = std::env::temp_dir().join(format!("cur-mapping-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("config.toml");
        load(&dir, false, 0, false, 86400, |_| {
            Some(json!([
                {"type":"currency","iso_code":"USD"},{"type":"currency","iso_code":"RON"},
                {"type":"crypto","iso_code":"BTC"},{"type":"metal","iso_code":"XAU"}
            ]))
        })
        .unwrap();
        load(&dir, true, 0, false, 86400, |_| {
            Some(json!([
                {"symbol":"SOL","id":"sol-other"},{"symbol":"SOL","id":"sol-solana"},
                {"symbol":"RON","id":"ron-ronin-token"},{"symbol":"BTC","id":"btc-bitcoin"}
            ]))
        })
        .unwrap();
        let read = || Catalog::open(&dir, 1, Mode::Normal, Config::read(&file).unwrap()).unwrap();
        fs::write(&file, "").unwrap();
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
        assert_eq!(catalog.list(None).matches.len(), 2);

        fs::write(&file, include_str!("../../config.example.toml")).unwrap();
        let catalog = read();
        assert_eq!(catalog.resolve("XBT"), Ok(Asset::Coin("btc-bitcoin")));
        assert_eq!(catalog.resolve("SOL"), Ok(Asset::Coin("sol-solana")));
        assert_eq!(catalog.resolve("RON"), Ok(Asset::Fiat("RON")));
        assert!(catalog.list(Some("XBT")).text().contains("btc-bitcoin"));
        assert!(
            catalog
                .list(Some("SOL"))
                .text()
                .contains("sol-other, sol-solana")
        );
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
