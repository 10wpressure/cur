use super::{Asset, Quote, read_price};
use crate::{
    catalog::Catalog,
    providers::{Provider, fiat},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::{Duration, Instant},
};

fn select<'a>(
    quotes: &mut BTreeMap<&'a str, Quote>,
    code: &'a str,
    candidate: Quote,
    higher_priority: &[Provider],
) {
    // A refresh can also cover the other currency. Respect the same order as a cache hit.
    let replace = quotes.get(code).is_none_or(|current| {
        if current.stale {
            return !candidate.stale || candidate.age_seconds < current.age_seconds;
        }
        !candidate.stale
            && current
                .provider
                .is_none_or(|p| !higher_priority.contains(&p))
    });
    if replace {
        quotes.insert(code, candidate);
    }
}

pub(super) fn quotes<'a>(
    assets: &BTreeSet<Asset<'a>>,
    dir: &Path,
    now: u64,
    catalog: &Catalog,
    start: Instant,
) -> BTreeMap<&'a str, Quote> {
    let ttl = catalog.config.cache.fiat_ttl;
    let codes: Vec<_> = assets
        .iter()
        .copied()
        .filter_map(|asset| match asset {
            Asset::Fiat(code) if code != "USD" => Some(code),
            _ => None,
        })
        .collect();
    let providers = &catalog.config.providers.fiat;
    let mut quotes = BTreeMap::new();
    let mut sources = Vec::new();
    // A fresh fallback beats a network retry. Otherwise keep the newest stale quote.
    for (i, &provider) in providers.iter().enumerate() {
        let cached = fiat::cached(provider, dir, now);
        for &code in &codes {
            let mut candidate = cached.get(code).map(|r| {
                let age = now - r.downloaded;
                Quote {
                    usd_price: r.usd_price,
                    provider: Some(provider),
                    observed_at: None,
                    effective_date: None,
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
                        observed_at: None,
                        effective_date: None,
                        age_seconds,
                        stale: age_seconds >= ttl,
                    });
                }
            }
            if let Some(q) = candidate {
                select(&mut quotes, code, q, &providers[..i]);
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

    if catalog.offline {
        return quotes;
    }
    let budget = Duration::from_secs(catalog.config.network.timeout.into());
    let start = if codes.iter().all(|code| quotes.contains_key(code)) {
        start
    } else {
        Instant::now()
    };
    for (i, (provider, cached)) in sources.iter().enumerate() {
        let can_help = |p| {
            codes
                .iter()
                .any(|&code| quotes.get(code).is_none_or(|q| q.stale) && fiat::supports(p, code))
        };
        if !can_help(*provider) {
            continue;
        }
        let reserve = sources[i + 1..].iter().any(|(p, _)| can_help(*p));
        let timeout = super::attempt_timeout(budget, start.elapsed(), reserve);
        if timeout.as_millis() == 0 {
            break;
        }
        let Some(rates) = fiat::refresh(*provider, dir, now, catalog, cached, timeout) else {
            continue;
        };
        for &code in &codes {
            if let Some(rate) = rates.get(code) {
                let q = Quote {
                    usd_price: rate.usd_price,
                    provider: Some(*provider),
                    observed_at: None,
                    effective_date: None,
                    age_seconds: 0,
                    stale: false,
                };
                select(&mut quotes, code, q, &providers[..i]);
            }
        }
    }
    quotes
}
