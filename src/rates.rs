use crate::config::Config;
use crate::io::{download, save};
use serde_json::Value;
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Asset<'a> {
    Fiat(&'a str),
    Coin(&'a str),
}

pub fn positive(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.).then_some(v)
}

impl Asset<'_> {
    fn usd_price(self, data: &Value) -> Option<f64> {
        match self {
            Self::Fiat(code) if data["base"] == "USD" && data["quote"] == code => {
                positive(1. / data["rate"].as_f64()?)
            }
            Self::Coin(id) if data["id"] == id => {
                positive(data["quotes"]["USD"]["price"].as_f64()?)
            }
            _ => None,
        }
    }

    fn fetch(self, timeout: u32) -> Option<f64> {
        let url = match self {
            Self::Fiat(code) => format!("https://api.frankfurter.dev/v2/rate/USD/{code}"),
            Self::Coin(id) => format!("https://api.coinpaprika.com/v1/tickers/{id}?quotes=USD"),
        };
        self.usd_price(&download(&url, timeout)?)
    }

    // USD per unit and age in seconds if refresh failed.
    pub fn quote(self, dir: &Path, now: u64, config: &Config) -> Result<(f64, u64), String> {
        self.quote_with(dir, now, config, |asset| {
            asset.fetch(config.network.timeout)
        })
    }

    pub fn quote_with(
        self,
        dir: &Path,
        now: u64,
        config: &Config,
        fetch: impl FnOnce(Self) -> Option<f64>,
    ) -> Result<(f64, u64), String> {
        let (key, ttl) = match self {
            Self::Fiat("USD") => return Ok((1., 0)),
            Self::Fiat(code) => (code, config.cache.fiat_ttl),
            Self::Coin(id) => (id, config.cache.crypto_ttl),
        };
        let kind = if matches!(self, Self::Coin(_)) {
            "coin"
        } else {
            "fiat"
        };
        let file = dir.join("rates").join(format!("{kind}-{key}.json"));
        let cached = fs::read(&file)
            .or_else(|_| fs::read(dir.join(format!("{key}.json")))) // Cache before rates/ was introduced.
            .ok()
            .and_then(|bytes| serde_json::from_slice::<(u64, f64)>(&bytes).ok())
            .and_then(|(time, price)| Some((positive(price)?, now.checked_sub(time)?)));
        if let Some((price, age)) = cached
            && age < ttl
        {
            return Ok((price, 0));
        }
        let Some(price) = fetch(self) else {
            return cached.ok_or_else(|| format!("No live or cached rate for {key}"));
        };
        if let Err(err) = save(&file, format!("[{now},{price}]").as_bytes()) {
            eprintln!("Could not cache the rate for {key}: {err}");
        }
        Ok((price, 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn refreshes_expired_quotes_and_falls_back_only_if_cached() {
        let dir = std::env::temp_dir().join(format!("cur-rates-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let config = Config::default();
        for (asset, ttl) in [
            (Asset::Coin("btc-bitcoin"), 300),
            (Asset::Fiat("EUR"), 21600),
        ] {
            assert!(asset.quote_with(&dir, 100, &config, |_| None).is_err());
            asset.quote_with(&dir, 100, &config, |_| Some(2.)).unwrap();
            assert_eq!(
                asset
                    .quote_with(&dir, 99 + ttl, &config, |_| panic!("unexpected fetch"))
                    .unwrap(),
                (2., 0)
            );
            assert_eq!(
                asset
                    .quote_with(&dir, 100 + ttl, &config, |_| None)
                    .unwrap(),
                (2., ttl)
            );
            assert_eq!(
                asset
                    .quote_with(&dir, 101 + ttl, &config, |_| Some(3.))
                    .unwrap(),
                (3., 0)
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn provider_quotes_are_usd_per_unit() {
        let rub = Asset::Fiat("RUB");
        let sol = Asset::Coin("sol-solana");
        assert_eq!(
            rub.usd_price(&json!({"base":"USD","quote":"RUB","rate":80})),
            Some(0.0125)
        );
        assert_eq!(
            rub.usd_price(&json!({"base":"USD","quote":"RUB","rate":0})),
            None
        );
        assert_eq!(
            sol.usd_price(&json!({"id":"sol-solana","quotes":{"USD":{"price":14}}})),
            Some(14.)
        );
        assert_eq!(
            sol.usd_price(&json!({"id":"sol-binance-peg-sol","quotes":{"USD":{"price":14}}})),
            None
        );
    }
}
