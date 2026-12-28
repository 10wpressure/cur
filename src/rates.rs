use crate::{
    config::Config,
    io::save,
    providers::{Provider, coingecko},
};
use serde::Serialize;
use std::{fs, path::Path};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Asset<'a> {
    Fiat(&'a str),
    Coin(&'a str),
}

pub fn positive(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.).then_some(v)
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Quote {
    pub usd_price: f64,
    pub provider: Option<Provider>,
    pub age_seconds: u64,
    pub stale: bool,
}

impl Asset<'_> {
    pub fn quote(self, dir: &Path, now: u64, config: &Config) -> Result<Quote, String> {
        self.quote_with(dir, now, config, |provider, id| {
            provider.fetch(id, config.network.timeout)
        })
    }

    pub fn quote_with(
        self,
        dir: &Path,
        now: u64,
        config: &Config,
        mut fetch: impl FnMut(Provider, &str) -> Option<f64>,
    ) -> Result<Quote, String> {
        let (key, ttl, providers) = match self {
            Self::Fiat("USD") => {
                return Ok(Quote {
                    usd_price: 1.,
                    provider: None,
                    age_seconds: 0,
                    stale: false,
                });
            }
            Self::Fiat(code) => (code, config.cache.fiat_ttl, &config.providers.fiat),
            Self::Coin(id) => (id, config.cache.crypto_ttl, &config.providers.crypto),
        };
        let mut fallback: Option<Quote> = None;
        let mut requests = Vec::with_capacity(providers.len());
        for &provider in providers {
            let (kind, id) = match provider {
                Provider::Frankfurter => ("fiat", key),
                Provider::CoinPaprika => ("coin", key),
                Provider::CoinGecko => {
                    let Some(id) = coingecko::mapped_id(key, &config.coingecko) else {
                        continue;
                    };
                    ("coingecko", id)
                }
            };
            let file = dir.join("rates").join(format!("{kind}-{id}.json"));
            let cached = fs::read(&file)
                .ok()
                .or_else(|| {
                    // Pre-rates/ caches never contained CoinGecko quotes.
                    if provider == Provider::CoinGecko {
                        return None;
                    }
                    fs::read(dir.join(format!("{key}.json"))).ok()
                })
                .and_then(|bytes| serde_json::from_slice::<(u64, f64)>(&bytes).ok())
                .and_then(|(time, price)| Some((positive(price)?, now.checked_sub(time)?)));
            if let Some((usd_price, age_seconds)) = cached {
                let quote = Quote {
                    usd_price,
                    age_seconds,
                    stale: age_seconds >= ttl,
                    provider: Some(provider),
                };
                if !quote.stale {
                    return Ok(quote);
                }
                if fallback.is_none_or(|prev| age_seconds < prev.age_seconds) {
                    fallback = Some(quote);
                }
            }
            requests.push((provider, id, file));
        }
        for (provider, id, file) in requests {
            if let Some(usd_price) = fetch(provider, id).and_then(positive) {
                if let Err(err) = save(&file, format!("[{now},{usd_price}]").as_bytes()) {
                    eprintln!("Could not cache the rate for {id}: {err}");
                }
                return Ok(Quote {
                    usd_price,
                    age_seconds: 0,
                    stale: false,
                    provider: Some(provider),
                });
            }
        }
        fallback.ok_or_else(|| format!("No live or cached rate for {key}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{coinpaprika, frankfurter};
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
            assert!(asset.quote_with(&dir, 100, &config, |_, _| None).is_err());
            asset
                .quote_with(&dir, 100, &config, |_, _| Some(2.))
                .unwrap();
            let fresh = asset
                .quote_with(&dir, 99 + ttl, &config, |_, _| panic!("unexpected fetch"))
                .unwrap();
            assert_eq!(
                (fresh.usd_price, fresh.age_seconds, fresh.stale),
                (2., ttl - 1, false)
            );
            let stale = asset
                .quote_with(&dir, 100 + ttl, &config, |_, _| None)
                .unwrap();
            assert_eq!(
                (stale.usd_price, stale.age_seconds, stale.stale),
                (2., ttl, true)
            );
            assert_eq!(
                asset
                    .quote_with(&dir, 101 + ttl, &config, |_, _| Some(3.))
                    .unwrap()
                    .usd_price,
                3.
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn fallback_uses_exact_ids_and_isolated_caches() {
        use Provider::*;
        let dir = std::env::temp_dir().join(format!("cur-fallback-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut cfg = Config::default();
        let btc = Asset::Coin("btc-bitcoin");
        let mut calls = vec![];
        let quote = btc
            .quote_with(&dir, 100, &cfg, |p, id| {
                calls.push((p, id.to_owned()));
                if p == CoinPaprika { Some(0.) } else { Some(2.) }
            })
            .unwrap();
        assert_eq!(
            calls,
            [
                (CoinPaprika, "btc-bitcoin".into()),
                (CoinGecko, "bitcoin".into())
            ]
        );
        assert_eq!(quote.provider, Some(CoinGecko));
        for now in [101, 102] {
            let hit = btc
                .quote_with(&dir, now, &cfg, |_, _| panic!("fresh fallback"))
                .unwrap();
            assert_eq!(
                (hit.provider, hit.age_seconds, hit.stale),
                (Some(CoinGecko), now - 100, false)
            );
        }
        cfg.providers.crypto = vec![CoinPaprika];
        assert!(btc.quote_with(&dir, 102, &cfg, |_, _| None).is_err());
        cfg.providers.crypto.push(CoinGecko);
        cfg.cache.crypto_ttl = 0;
        assert_eq!(
            btc.quote_with(&dir, 103, &cfg, |_, _| Some(3.))
                .unwrap()
                .provider,
            Some(CoinPaprika)
        );
        cfg.cache.crypto_ttl = 300;
        assert_eq!(
            btc.quote_with(&dir, 104, &cfg, |_, _| panic!())
                .unwrap()
                .usd_price,
            3.
        );
        cfg.providers.crypto.reverse();
        assert_eq!(
            btc.quote_with(&dir, 104, &cfg, |_, _| panic!())
                .unwrap()
                .usd_price,
            2.
        );
        let stale = btc.quote_with(&dir, 500, &cfg, |_, _| None).unwrap();
        assert_eq!(
            (stale.usd_price, stale.age_seconds, stale.stale),
            (3., 397, true)
        );
        cfg.providers.crypto = vec![CoinGecko];
        assert!(
            Asset::Coin("btc-bobby-the-cat")
                .quote_with(&dir, 102, &cfg, |_, _| panic!())
                .is_err()
        );
        cfg.coingecko.insert("btc-bitcoin".into(), "custom".into());
        assert!(
            btc.quote_with(&dir, 102, &cfg, |_, id| {
                assert_eq!(id, "custom");
                None
            })
            .is_err()
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn provider_quotes_are_usd_per_unit() {
        assert_eq!(
            frankfurter::price("RUB", &json!({"base":"USD","quote":"RUB","rate":80})),
            Some(0.0125)
        );
        assert!(
            frankfurter::price("RUB", &json!({"base":"USD","quote":"RUB","rate":0}))
                .and_then(positive)
                .is_none()
        );
        let sol = json!({"id":"sol-solana","quotes":{"USD":{"price":14}}});
        assert_eq!(coinpaprika::price("sol-solana", &sol), Some(14.));
        assert!(coinpaprika::price("sol-other", &sol).is_none());
        assert!(coingecko::price("bitcoin", &json!({"other":{"usd":123}})).is_none());
    }
}
