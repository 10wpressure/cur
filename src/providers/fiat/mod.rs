mod banks;
pub mod frankfurter;

use super::Provider;
use crate::{
    catalog::Catalog,
    io::{download_bytes, save},
    rates::positive,
};
use chrono::{DateTime, NaiveDate};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Rate {
    pub downloaded: u64,
    date: NaiveDate,
    pub usd_price: f64,
}

pub type Snapshot = BTreeMap<String, Rate>;

fn day(timestamp: u64) -> Option<NaiveDate> {
    Some(DateTime::from_timestamp(timestamp.try_into().ok()?, 0)?.date_naive())
}

fn valid_date(date: NaiveDate, downloaded: u64) -> bool {
    day(downloaded).is_some_and(|today| date >= DateTime::UNIX_EPOCH.date_naive() && date <= today)
}

impl Rate {
    pub fn recent(self, now: u64) -> bool {
        day(now).is_some_and(|today| (0..=7).contains(&(today - self.date).num_days()))
    }
}

pub fn supports(provider: Provider, code: &str) -> bool {
    match provider {
        Provider::Frankfurter => true,
        Provider::Ecb if code == "RUB" => false,
        Provider::Ecb | Provider::Cbr => !matches!(code, "XAU" | "XAG" | "XPT" | "XPD"),
        _ => false,
    }
}

fn file(provider: Provider) -> &'static str {
    match provider {
        Provider::Frankfurter => "rates/frankfurter.json",
        Provider::Cbr => "rates/cbr.json",
        Provider::Ecb => "rates/ecb.json",
        _ => unreachable!("validated fiat provider"),
    }
}

pub fn cached(provider: Provider, dir: &Path, now: u64) -> Snapshot {
    read_snapshot(provider, dir, now).unwrap_or_default()
}

fn read_snapshot(provider: Provider, dir: &Path, now: u64) -> io::Result<Snapshot> {
    let mut rates: Snapshot = match fs::read(dir.join(file(provider))) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Snapshot::new()),
        Err(err) => return Err(err),
    };
    rates.retain(|code, r| {
        supports(provider, code)
            && r.downloaded <= now
            && valid_date(r.date, r.downloaded)
            && positive(r.usd_price).is_some()
    });
    Ok(rates)
}

fn store(
    provider: Provider,
    dir: &Path,
    before: &Snapshot,
    rates: &mut Snapshot,
) -> io::Result<()> {
    let path = dir.join(file(provider));
    fs::create_dir_all(path.parent().unwrap())?;
    // The snapshot itself is replaced by rename, so lock a stable sibling.
    let lock = fs::File::options()
        .create(true)
        .append(true)
        .open(path.with_extension("lock"))?;
    lock.lock()?;
    let now = UNIX_EPOCH.elapsed().map_err(io::Error::other)?.as_secs();
    let mut latest = read_snapshot(provider, dir, now)?;
    merge(before, &mut latest, rates);
    save(&path, &serde_json::to_vec(&latest)?)
}

fn merge(before: &Snapshot, latest: &mut Snapshot, rates: &mut Snapshot) {
    for (code, rate) in rates {
        // On a same-second tie, keep a concurrent write but allow a sequential refresh.
        if let Some(current) = latest.get(code)
            && before.get(code) != Some(current)
            && (current.date, current.downloaded) >= (rate.date, rate.downloaded)
        {
            *rate = *current;
        } else {
            latest.insert(code.clone(), *rate);
        }
    }
}

pub fn refresh(
    provider: Provider,
    dir: &Path,
    now: u64,
    catalog: &Catalog,
    cached: &Snapshot,
    timeout: Duration,
) -> Option<Snapshot> {
    let get = |url: &str| download_bytes(url, timeout);
    let mut rates = match provider {
        Provider::Frankfurter => {
            let data = serde_json::from_slice(&get(frankfurter::RATES)?).ok()?;
            frankfurter::parse(&data, now, catalog)?
        }
        Provider::Cbr => banks::cbr(&get(&banks::cbr_url(day(now)?))?, now)?,
        Provider::Ecb => banks::ecb(&get(banks::ECB)?, now)?,
        _ => return None,
    };
    // Never renew a missing, expired or older observation on a partial refresh.
    rates.retain(|code, new| {
        new.recent(now)
            && supports(provider, code)
            && catalog.has_fiat(code)
            && cached.get(code).is_none_or(|old| new.date >= old.date)
    });
    if rates.is_empty() {
        return None;
    }
    if let Err(err) = store(provider, dir, cached, &mut rates) {
        eprintln!("Could not cache {provider:?} rates: {err}");
    }
    Some(rates)
}

#[test]
fn same_day_refresh_respects_download_time_and_concurrent_writes() {
    let quote = |downloaded, usd_price| Rate {
        date: day(1704326400).unwrap(),
        downloaded,
        usd_price,
    };
    let snapshot = |rate| Snapshot::from([("PLN".into(), rate)]);
    let current = quote(1704326401, 0.25);
    let same_second = quote(current.downloaded, 0.20);
    let newer = quote(current.downloaded + 1, 0.20);
    for (before, incoming, expected) in [
        (
            Snapshot::new(),
            quote(current.downloaded - 1, 0.20),
            current,
        ),
        (Snapshot::new(), same_second, current),
        (snapshot(current), same_second, same_second),
        (Snapshot::new(), newer, newer),
    ] {
        let mut latest = snapshot(current);
        let mut rates = snapshot(incoming);
        merge(&before, &mut latest, &mut rates);
        assert_eq!(latest["PLN"], expected);
        assert_eq!(rates["PLN"], expected);
    }
}
