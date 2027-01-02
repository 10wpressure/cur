mod fiat;
mod history;

use crate::{
    catalog::Catalog,
    io::{download_bytes, lock_cache, read_cache, save},
    providers::{Provider, coingecko, coinpaprika},
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
    sync::{LazyLock, OnceLock},
    thread,
    time::{Duration, Instant, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_date: Option<NaiveDate>,
}

pub fn quotes<'a>(
    assets: &BTreeSet<Asset<'a>>,
    dir: &Path,
    now: u64,
    catalog: &Catalog,
    start: Instant,
    date: Option<NaiveDate>,
) -> BTreeMap<Asset<'a>, Result<Quote, String>> {
    let historical = OnceLock::new();
    let fiat = LazyLock::new(|| fiat::quotes(assets, dir, now, catalog, start));
    let quote = |asset: Asset| match (asset, date) {
        (Asset::Fiat("USD"), _) => Ok(Quote {
            usd_price: 1.,
            provider: None,
            effective_date: date,
            observed_at: None,
            age_seconds: 0,
            stale: false,
        }),
        (Asset::Fiat(code), Some(day)) => historical
            .get_or_init(|| history::fiat(dir, now, catalog, day))
            .as_ref()
            .map_err(Clone::clone)?
            .get(code)
            .copied()
            .ok_or_else(|| format!("No rate for {code} on {day}")),
        (Asset::Coin(key), Some(day)) => history::coin(dir, now, catalog, day, key),
        (Asset::Fiat(code), None) => fiat.get(code).copied().ok_or_else(|| {
            if catalog.offline {
                format!("No cached rate for {code}")
            } else {
                format!("No live or cached rate for {code}")
            }
        }),
        (Asset::Coin(key), None) => coin_quote(key, dir, now, catalog, start, fetch_coin),
    };
    let mut prices = BTreeMap::new();
    // Keep two concurrent lookups at most, even for a long list of targets.
    let mut coins = assets
        .iter()
        .copied()
        .filter(|a| matches!(a, Asset::Coin(_)));
    let fiat_asset = assets
        .iter()
        .copied()
        .find(|a| matches!(a, Asset::Fiat(c) if *c != "USD"));
    let mut pending = fiat_asset.into_iter().chain(&mut coins);
    while let Some(first) = pending.next() {
        if let Some(second) = pending.next() {
            thread::scope(|scope| {
                let task = scope.spawn(|| quote(first));
                prices.insert(second, quote(second));
                prices.insert(first, task.join().unwrap());
            });
        } else {
            prices.insert(first, quote(first));
        }
    }
    for &asset in assets {
        prices.entry(asset).or_insert_with(|| quote(asset));
    }
    prices
}

pub fn read_price(file: &Path, now: u64) -> Option<(f64, u64)> {
    let (time, price) = read_cache::<(u64, f64)>(file).ok()??;
    Some((positive(price)?, now.checked_sub(time)?))
}

// Field order also accepts legacy [downloaded, usd_price] arrays.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
struct CoinRate {
    downloaded: u64,
    usd_price: f64,
    #[serde(default)]
    observed_at: Option<u64>,
}

pub fn cached_coin(path: &Path, now: u64) -> io::Result<Option<(u64, bool)>> {
    Ok(read_cache::<CoinRate>(path)?
        .filter(|r| r.valid(now))
        .map(|r| (now - r.downloaded, r.recent(now))))
}

impl CoinRate {
    fn valid(self, now: u64) -> bool {
        self.downloaded <= now
            && positive(self.usd_price).is_some()
            && self
                .observed_at
                .is_none_or(|t| t <= self.downloaded.saturating_add(60))
    }

    fn recent(self, now: u64) -> bool {
        self.observed_at
            .is_none_or(|t| now.saturating_sub(t) <= 3600)
    }

    fn usable(self, now: u64, before: Option<CoinRate>) -> bool {
        self.valid(now)
            && self.recent(now)
            && before.is_none_or(|old| self.observed_at >= old.observed_at)
    }

    fn quote(self, provider: Provider, now: u64, stale: bool) -> Quote {
        Quote {
            usd_price: self.usd_price,
            age_seconds: now.saturating_sub(self.downloaded),
            provider: Some(provider),
            observed_at: self.observed_at,
            effective_date: None,
            stale,
        }
    }
}

fn store_coin(
    file: &Path,
    before: Option<CoinRate>,
    new: CoinRate,
) -> io::Result<Option<CoinRate>> {
    let _lock = lock_cache(file)?;
    let now = UNIX_EPOCH.elapsed().map_err(io::Error::other)?.as_secs();
    if let Some(current) = read_cache::<CoinRate>(file)?.filter(|r| r.valid(now)) {
        if current.downloaded > new.downloaded
            || (current.downloaded == new.downloaded && Some(current) != before)
        {
            return Ok(current.recent(new.downloaded).then_some(current));
        }
        if new.observed_at < current.observed_at {
            return Ok(None);
        }
    }
    save(file, &serde_json::to_vec(&new)?)?;
    Ok(Some(new))
}

fn attempt_timeout(budget: Duration, elapsed: Duration, reserve: bool) -> Duration {
    let remaining = budget.saturating_sub(elapsed);
    if reserve { remaining / 2 } else { remaining }
}

enum FetchError {
    Network,
    Invalid,
}

fn fetch_coin(
    provider: Provider,
    id: &str,
    timeout: Duration,
) -> Result<(f64, Option<u64>), FetchError> {
    let get = |url: &str| {
        let bytes = download_bytes(url, timeout).ok_or(FetchError::Network)?;
        serde_json::from_slice(&bytes).map_err(|_| FetchError::Invalid)
    };
    match provider {
        Provider::CoinPaprika => coinpaprika::price(id, &get(&coinpaprika::url(id))?),
        Provider::CoinGecko => coingecko::price(id, &get(&coingecko::url(id))?),
        _ => unreachable!("validated crypto provider"),
    }
    .ok_or(FetchError::Invalid)
}

fn record_failure(file: &Path, before: Option<CoinRate>, now: u64) -> io::Result<()> {
    let _lock = lock_cache(file)?;
    // A concurrent successful refresh supersedes this failure.
    if read_cache::<CoinRate>(file)? == before {
        save(&file.with_extension("retry"), now.to_string().as_bytes())?;
    }
    Ok(())
}

fn coin_quote(
    key: &str,
    dir: &Path,
    now: u64,
    catalog: &Catalog,
    start: Instant,
    mut fetch: impl FnMut(Provider, &str, Duration) -> Result<(f64, Option<u64>), FetchError>,
) -> Result<Quote, String> {
    let config = &catalog.config;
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
        let before = read_cache::<CoinRate>(&file)
            .ok()
            .flatten()
            .filter(|r| r.valid(now));
        let cached = before.or_else(|| {
            // Pre-rates/ caches never contained CoinGecko quotes.
            if provider == Provider::CoinGecko {
                return None;
            }
            read_cache::<CoinRate>(&dir.join(format!("{key}.json")))
                .ok()?
                .filter(|r| r.valid(now))
        });
        if let Some(rate) = cached {
            let quote = rate.quote(
                provider,
                now,
                now - rate.downloaded >= ttl || !rate.recent(now),
            );
            if !quote.stale {
                return Ok(quote);
            }
            if fallback.is_none_or(|prev| quote.age_seconds < prev.age_seconds) {
                fallback = Some(quote);
            }
        }
        requests.push((provider, id, file, before));
    }
    if catalog.offline {
        return fallback.ok_or_else(|| format!("No cached rate for {key}"));
    }
    let budget = Duration::from_secs(config.network.timeout.into());
    let mut requests = requests.into_iter();
    while let Some((provider, id, file, before)) = requests.next() {
        // Without a usable price, keep the full timeout for each provider.
        let timeout = if fallback.is_some() {
            attempt_timeout(budget, start.elapsed(), !requests.as_slice().is_empty())
        } else {
            budget
        };
        let candidate = |usd_price, observed_at| {
            let rate = CoinRate {
                downloaded: now,
                usd_price,
                observed_at,
            };
            rate.usable(now, before).then_some(rate)
        };
        let ticker = if provider == Provider::CoinPaprika {
            catalog
                .tickers
                .get(id)
                .and_then(|&(price, time)| candidate(price, Some(time)))
        } else {
            None
        };
        let Some(rate) = ticker.or_else(|| {
            if timeout.as_millis() == 0 {
                return None;
            }
            let retry = ttl > 0 && fallback.is_some();
            if retry
                && read_cache::<u64>(&file.with_extension("retry"))
                    .ok()
                    .flatten()
                    .is_some_and(|failed| {
                        failed <= now
                            && now - failed < ttl.min(10)
                            && before.is_none_or(|r| r.downloaded < failed)
                    })
            {
                return None;
            }
            match fetch(provider, id, timeout) {
                Ok((price, observed)) => candidate(price, observed),
                Err(FetchError::Network) if retry => {
                    if let Err(e) = record_failure(&file, before, now) {
                        eprintln!("Could not record failed refresh for {id}: {e}");
                    }
                    None
                }
                Err(_) => None,
            }
        }) else {
            continue;
        };
        let stored = store_coin(&file, before, rate).unwrap_or_else(|err| {
            eprintln!("Could not cache the rate for {id}: {err}");
            Some(rate)
        });
        if let Some(rate) = stored {
            return Ok(rate.quote(provider, now, false));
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
        let sample = |downloaded, usd_price| CoinRate {
            downloaded,
            usd_price,
            observed_at: None,
        };
        let winner = sample(101, 2.);
        store_coin(&file, None, winner).unwrap();
        for start in [100, 101] {
            assert_eq!(
                store_coin(&file, None, sample(start, 1.)).unwrap(),
                Some(winner)
            );
        }
        let newer = sample(101, 3.);
        assert_eq!(store_coin(&file, Some(winner), newer).unwrap(), Some(newer));
        record_failure(&file, Some(winner), 102).unwrap();
        assert!(!file.with_extension("retry").exists());
        fs::remove_file(&file).unwrap();
        fs::remove_file(file.with_extension("lock")).unwrap();
    }

    #[test]
    fn expired_budget_only_skips_requests_with_a_cached_price() {
        let budget = Duration::from_secs(2);
        assert_eq!(
            attempt_timeout(budget, Duration::from_millis(600), true),
            Duration::from_millis(700)
        );
        assert_eq!(
            attempt_timeout(budget, Duration::from_millis(1800), false),
            Duration::from_millis(200)
        );
        let start = Instant::now() - budget;
        let dir = std::env::temp_dir().join(format!("cur-limit-{}", std::process::id()));
        let cat = Catalog::default();
        let cold = coin_quote("btc-bitcoin", &dir, 100, &cat, start, |_, _, timeout| {
            assert_eq!(timeout, budget);
            Ok((100., None))
        })
        .unwrap();
        assert!(!cold.stale);
        let stale = coin_quote("btc-bitcoin", &dir, 401, &cat, start, |_, _, _| {
            panic!("exhausted")
        })
        .unwrap();
        assert!(stale.stale);
        assert_eq!(stale.usd_price, 100.);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refreshes_expired_quotes_and_falls_back_only_if_cached() {
        let dir = std::env::temp_dir().join(format!("cur-rates-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let cat = Catalog::default();
        let asset = "btc-bitcoin";
        let ttl = cat.config.cache.crypto_ttl;
        assert!(
            coin_quote(asset, &dir, 100, &cat, Instant::now(), |_, _, _| Err(
                FetchError::Network
            ))
            .is_err()
        );
        coin_quote(asset, &dir, 100, &cat, Instant::now(), |_, _, _| {
            Ok((2., None))
        })
        .unwrap();
        let fresh = coin_quote(asset, &dir, 99 + ttl, &cat, Instant::now(), |_, _, _| {
            panic!("unexpected fetch")
        })
        .unwrap();
        assert_eq!(
            (fresh.usd_price, fresh.age_seconds, fresh.stale),
            (2., ttl - 1, false)
        );
        let stale = coin_quote(asset, &dir, 100 + ttl, &cat, Instant::now(), |_, _, _| {
            Err(FetchError::Network)
        })
        .unwrap();
        assert_eq!(
            (stale.usd_price, stale.age_seconds, stale.stale),
            (2., ttl, true)
        );
        let waiting = coin_quote(asset, &dir, 109 + ttl, &cat, Instant::now(), |_, _, _| {
            panic!("retry too early")
        })
        .unwrap();
        assert!(waiting.stale);
        assert_eq!(waiting.age_seconds, ttl + 9);
        assert_eq!(
            coin_quote(asset, &dir, 110 + ttl, &cat, Instant::now(), |_, _, _| Ok(
                (3., None)
            ))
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
        let mut cat = Catalog::default();
        let btc = "btc-bitcoin";
        let mut calls = vec![];
        let quote = coin_quote(btc, &dir, 100, &cat, Instant::now(), |p, id, _| {
            calls.push((p, id.to_owned()));
            if p == CoinPaprika {
                Ok((0., None))
            } else {
                Ok((2., None))
            }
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
            let hit = coin_quote(btc, &dir, now, &cat, Instant::now(), |_, _, _| {
                panic!("fresh fallback")
            })
            .unwrap();
            assert_eq!(
                (hit.provider, hit.age_seconds, hit.stale),
                (Some(CoinGecko), now - 100, false)
            );
        }
        cat.config.providers.crypto = vec![CoinPaprika];
        assert!(
            coin_quote(btc, &dir, 102, &cat, Instant::now(), |_, _, _| Err(
                FetchError::Network
            ))
            .is_err()
        );
        cat.config.providers.crypto.push(CoinGecko);
        cat.config.cache.crypto_ttl = 0;
        assert_eq!(
            coin_quote(btc, &dir, 103, &cat, Instant::now(), |_, _, _| Ok((
                3., None
            )))
            .unwrap()
            .provider,
            Some(CoinPaprika)
        );
        cat.config.cache.crypto_ttl = 300;
        assert_eq!(
            coin_quote(btc, &dir, 104, &cat, Instant::now(), |_, _, _| panic!())
                .unwrap()
                .usd_price,
            3.
        );
        cat.config.providers.crypto.reverse();
        assert_eq!(
            coin_quote(btc, &dir, 104, &cat, Instant::now(), |_, _, _| panic!())
                .unwrap()
                .usd_price,
            2.
        );
        let stale = coin_quote(btc, &dir, 500, &cat, Instant::now(), |_, _, _| {
            Err(FetchError::Network)
        })
        .unwrap();
        assert_eq!(
            (stale.usd_price, stale.age_seconds, stale.stale),
            (3., 397, true)
        );
        cat.config.providers.crypto = vec![CoinGecko];
        assert!(
            coin_quote(
                "btc-bobby-the-cat",
                &dir,
                102,
                &cat,
                Instant::now(),
                |_, _, _| panic!()
            )
            .is_err()
        );
        cat.config
            .coingecko
            .insert("btc-bitcoin".into(), "custom".into());
        assert!(
            coin_quote(btc, &dir, 102, &cat, Instant::now(), |_, id, _| {
                assert_eq!(id, "custom");
                Err(FetchError::Network)
            })
            .is_err()
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn provider_times_are_distinct_from_download_time() {
        let mut sol =
            json!({"id":"sol","last_updated":"2026-01-01T00:00:00Z","quotes":{"USD":{"price":14}}});
        let observed = 1767225600;
        assert_eq!(coinpaprika::price("sol", &sol), Some((14., Some(observed))));
        sol["last_updated"] = json!("bad date");
        assert_eq!(coinpaprika::price("sol", &sol), None);
        let rate = CoinRate {
            downloaded: observed + 3500,
            usd_price: 14.,
            observed_at: Some(observed),
        };
        assert!(rate.recent(observed + 3600));
        assert!(!rate.recent(observed + 3601));
        assert!(
            !CoinRate {
                observed_at: Some(rate.downloaded + 61),
                ..rate
            }
            .valid(rate.downloaded)
        );
    }

    #[test]
    fn provider_quotes_are_usd_per_unit() {
        let sol = json!({"id":"sol-solana","quotes":{"USD":{"price":14}}});
        assert_eq!(coinpaprika::price("sol-solana", &sol), Some((14., None)));
        assert!(coinpaprika::price("sol-other", &sol).is_none());
        assert!(coingecko::price("bitcoin", &json!({"other":{"usd":123}})).is_none());
    }
}
