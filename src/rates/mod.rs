mod fiat;

use crate::{
    catalog::Catalog,
    config::Config,
    io::{download, lock_cache, read_cache, save},
    providers::{Provider, coingecko, coinpaprika},
};
use serde::Serialize;
use std::{io, path::Path, sync::LazyLock, thread, time::UNIX_EPOCH};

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

pub fn quotes(
    src: Asset,
    dst: Asset,
    dir: &Path,
    now: u64,
    catalog: &Catalog,
) -> Result<(Quote, Quote), String> {
    let cfg = &catalog.config;
    let fiat = LazyLock::new(|| fiat::quotes([src, dst], dir, now, catalog));
    let get = |url: &str| download(url, cfg.network.timeout);
    let quote = |asset: Asset| match asset {
        Asset::Fiat("USD") => Ok(Quote {
            usd_price: 1.,
            provider: None,
            age_seconds: 0,
            stale: false,
        }),
        Asset::Fiat(code) => fiat
            .get(code)
            .copied()
            .ok_or_else(|| format!("No live or cached rate for {code}")),
        Asset::Coin(key) => coin_quote(key, dir, now, cfg, |provider, id| match provider {
            Provider::CoinPaprika => coinpaprika::price(id, &get(&coinpaprika::url(id))?),
            Provider::CoinGecko => coingecko::price(id, &get(&coingecko::url(id))?),
            _ => None,
        }),
    };
    if matches!((src, dst), (Asset::Fiat(_), Asset::Fiat(_))) {
        return Ok((quote(src)?, quote(dst)?));
    }
    thread::scope(|scope| {
        let first = scope.spawn(|| quote(src));
        let second = quote(dst);
        Ok((first.join().unwrap()?, second?))
    })
}

fn read_price(file: &Path, now: u64) -> Option<(f64, u64)> {
    let (time, price) = read_cache::<(u64, f64)>(file).ok()??;
    Some((positive(price)?, now.checked_sub(time)?))
}

fn store_coin(file: &Path, before: Option<(u64, f64)>, now: u64, price: f64) -> io::Result<f64> {
    let _lock = lock_cache(file)?;
    let current = read_cache::<(u64, f64)>(file)?;
    if let Some((time, value)) = current
        && (time > now || (time == now && current != before))
        && time <= UNIX_EPOCH.elapsed().map_err(io::Error::other)?.as_secs()
        && positive(value).is_some()
    {
        return Ok(value);
    }
    save(file, &serde_json::to_vec(&(now, price))?)?;
    Ok(price)
}

fn coin_quote(
    key: &str,
    dir: &Path,
    now: u64,
    config: &Config,
    mut fetch: impl FnMut(Provider, &str) -> Option<f64>,
) -> Result<Quote, String> {
    let providers = &config.providers.crypto;
    let ttl = config.cache.crypto_ttl;
    let mut fallback: Option<Quote> = None;
    let mut requests = Vec::with_capacity(providers.len());
    for &provider in providers {
        let (kind, id) = match provider {
            Provider::Frankfurter | Provider::Cbr | Provider::Ecb => continue,
            Provider::CoinPaprika => ("coin", key),
            Provider::CoinGecko => {
                let Some(id) = coingecko::mapped_id(key, &config.coingecko) else {
                    continue;
                };
                ("coingecko", id)
            }
        };
        let file = dir.join("rates").join(format!("{kind}-{id}.json"));
        let before = read_cache::<(u64, f64)>(&file).ok().flatten();
        let cached = before
            .and_then(|(time, price)| Some((positive(price)?, now.checked_sub(time)?)))
            .or_else(|| {
                // Pre-rates/ caches never contained CoinGecko quotes.
                if provider == Provider::CoinGecko {
                    return None;
                }
                read_price(&dir.join(format!("{key}.json")), now)
            });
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
        requests.push((provider, id, file, before));
    }
    for (provider, id, file, before) in requests {
        if let Some(usd_price) = fetch(provider, id).and_then(positive) {
            let usd_price = store_coin(&file, before, now, usd_price).unwrap_or_else(|err| {
                eprintln!("Could not cache the rate for {id}: {err}");
                usd_price
            });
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn same_second_coin_writes_distinguish_sequential_refreshes() {
        let file = std::env::temp_dir().join(format!("cur-coin-{}.json", std::process::id()));
        store_coin(&file, None, 101, 2.).unwrap();
        for start in [100, 101] {
            assert_eq!(store_coin(&file, None, start, 1.).unwrap(), 2.);
        }
        assert_eq!(store_coin(&file, Some((101, 2.)), 101, 3.).unwrap(), 3.);
        fs::remove_file(&file).unwrap();
        fs::remove_file(file.with_extension("lock")).unwrap();
    }

    #[test]
    fn refreshes_expired_quotes_and_falls_back_only_if_cached() {
        let dir = std::env::temp_dir().join(format!("cur-rates-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let config = Config::default();
        let asset = "btc-bitcoin";
        let ttl = config.cache.crypto_ttl;
        assert!(coin_quote(asset, &dir, 100, &config, |_, _| None).is_err());
        coin_quote(asset, &dir, 100, &config, |_, _| Some(2.)).unwrap();
        let fresh = coin_quote(asset, &dir, 99 + ttl, &config, |_, _| {
            panic!("unexpected fetch")
        })
        .unwrap();
        assert_eq!(
            (fresh.usd_price, fresh.age_seconds, fresh.stale),
            (2., ttl - 1, false)
        );
        let stale = coin_quote(asset, &dir, 100 + ttl, &config, |_, _| None).unwrap();
        assert_eq!(
            (stale.usd_price, stale.age_seconds, stale.stale),
            (2., ttl, true)
        );
        assert_eq!(
            coin_quote(asset, &dir, 101 + ttl, &config, |_, _| Some(3.))
                .unwrap()
                .usd_price,
            3.
        );

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn fallback_uses_exact_ids_and_isolated_caches() {
        use Provider::*;
        let dir = std::env::temp_dir().join(format!("cur-fallback-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut cfg = Config::default();
        let btc = "btc-bitcoin";
        let mut calls = vec![];
        let quote = coin_quote(btc, &dir, 100, &cfg, |p, id| {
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
            let hit = coin_quote(btc, &dir, now, &cfg, |_, _| panic!("fresh fallback")).unwrap();
            assert_eq!(
                (hit.provider, hit.age_seconds, hit.stale),
                (Some(CoinGecko), now - 100, false)
            );
        }
        cfg.providers.crypto = vec![CoinPaprika];
        assert!(coin_quote(btc, &dir, 102, &cfg, |_, _| None).is_err());
        cfg.providers.crypto.push(CoinGecko);
        cfg.cache.crypto_ttl = 0;
        assert_eq!(
            coin_quote(btc, &dir, 103, &cfg, |_, _| Some(3.))
                .unwrap()
                .provider,
            Some(CoinPaprika)
        );
        cfg.cache.crypto_ttl = 300;
        assert_eq!(
            coin_quote(btc, &dir, 104, &cfg, |_, _| panic!())
                .unwrap()
                .usd_price,
            3.
        );
        cfg.providers.crypto.reverse();
        assert_eq!(
            coin_quote(btc, &dir, 104, &cfg, |_, _| panic!())
                .unwrap()
                .usd_price,
            2.
        );
        let stale = coin_quote(btc, &dir, 500, &cfg, |_, _| None).unwrap();
        assert_eq!(
            (stale.usd_price, stale.age_seconds, stale.stale),
            (3., 397, true)
        );
        cfg.providers.crypto = vec![CoinGecko];
        assert!(coin_quote("btc-bobby-the-cat", &dir, 102, &cfg, |_, _| panic!()).is_err());
        cfg.coingecko.insert("btc-bitcoin".into(), "custom".into());
        assert!(
            coin_quote(btc, &dir, 102, &cfg, |_, id| {
                assert_eq!(id, "custom");
                None
            })
            .is_err()
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn provider_quotes_are_usd_per_unit() {
        let sol = json!({"id":"sol-solana","quotes":{"USD":{"price":14}}});
        assert_eq!(coinpaprika::price("sol-solana", &sol), Some(14.));
        assert!(coinpaprika::price("sol-other", &sol).is_none());
        assert!(coingecko::price("bitcoin", &json!({"other":{"usd":123}})).is_none());
    }
}
