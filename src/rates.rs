use crate::{
    catalog::Catalog,
    config::Config,
    io::{download, save},
    providers::{Provider, coingecko, coinpaprika, fiat},
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::LazyLock,
    thread,
    time::{Duration, Instant},
};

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
    let fiat = LazyLock::new(|| fiat_quotes([src, dst], dir, now, catalog));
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
    let (time, price) = serde_json::from_slice::<(u64, f64)>(&fs::read(file).ok()?).ok()?;
    Some((positive(price)?, now.checked_sub(time)?))
}

fn fiat_quotes<'a>(
    assets: [Asset<'a>; 2],
    dir: &Path,
    now: u64,
    catalog: &Catalog,
) -> BTreeMap<&'a str, Quote> {
    let ttl = catalog.config.cache.fiat_ttl;
    let codes: Vec<_> = assets
        .into_iter()
        .filter_map(|asset| match asset {
            Asset::Fiat(code) if code != "USD" => Some(code),
            _ => None,
        })
        .collect();
    let mut quotes: BTreeMap<&str, Quote> = BTreeMap::new();
    let mut sources = Vec::new();
    // A fresh fallback beats a network retry. Otherwise keep the newest stale quote.
    for &provider in &catalog.config.providers.fiat {
        let cached = fiat::cached(provider, dir, now);
        for &code in &codes {
            let mut candidate = cached.get(code).map(|r| {
                let age = now - r.downloaded;
                Quote {
                    usd_price: r.usd_price,
                    provider: Some(provider),
                    age_seconds: age,
                    stale: age >= ttl || !r.recent(now),
                }
            });
            if provider == Provider::Frankfurter && candidate.is_none_or(|q| q.stale) {
                let legacy = read_price(&dir.join(format!("rates/fiat-{code}.json")), now)
                    .or_else(|| read_price(&dir.join(format!("{code}.json")), now));
                if let Some((usd_price, age_seconds)) = legacy
                    && candidate.is_none_or(|q| age_seconds < q.age_seconds || age_seconds < ttl)
                {
                    candidate = Some(Quote {
                        usd_price,
                        provider: Some(provider),
                        age_seconds,
                        stale: age_seconds >= ttl,
                    });
                }
            }
            if let Some(q) = candidate
                && quotes
                    .get(code)
                    .is_none_or(|old| old.stale && (!q.stale || q.age_seconds < old.age_seconds))
            {
                quotes.insert(code, q);
            }
        }
        if codes
            .iter()
            .all(|code| quotes.get(code).is_some_and(|q| !q.stale))
        {
            return quotes;
        }
        sources.push((provider, cached));
    }

    let budget = Duration::from_secs(catalog.config.network.timeout.into());
    let start = Instant::now();
    for (i, (provider, cached)) in sources.iter().enumerate() {
        let can_help = |p| {
            codes
                .iter()
                .any(|&code| quotes.get(code).is_none_or(|q| q.stale) && fiat::supports(p, code))
        };
        if !can_help(*provider) {
            continue;
        }
        let remaining = budget.saturating_sub(start.elapsed());
        // Reserve half of the remaining budget for the next eligible source.
        let timeout = if sources[i + 1..].iter().any(|(p, _)| can_help(*p)) {
            remaining / 2
        } else {
            remaining
        };
        let Some(rates) = fiat::refresh(*provider, dir, now, catalog, cached, timeout) else {
            continue;
        };
        for &code in &codes {
            // Keep a successful higher-priority leg when only the other leg failed.
            if let Some(rate) = rates.get(code)
                && quotes
                    .get(code)
                    .is_none_or(|q| q.stale || *provider == Provider::Frankfurter)
            {
                quotes.insert(
                    code,
                    Quote {
                        usd_price: rate.usd_price,
                        provider: Some(*provider),
                        age_seconds: 0,
                        stale: false,
                    },
                );
            }
        }
    }
    quotes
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
        let cached = read_price(&file, now).or_else(|| {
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
