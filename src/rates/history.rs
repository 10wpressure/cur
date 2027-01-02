use super::{Quote, positive};
use crate::{
    catalog::Catalog,
    io::{download, lock_cache, read_cache, save},
    providers::{Provider, fiat::frankfurter},
};
use chrono::NaiveDate;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path, time::Duration};

// The cache is keyed by UTC day and exact provider ID, never by the display ticker.
struct History<'a> {
    dir: &'a Path,
    catalog: &'a Catalog,
    now: u64,
    day: NaiveDate,
}

impl History<'_> {
    fn load<T>(
        &self,
        id: &str,
        url: &str,
        ttl: u64,
        parse: impl Fn(&Value) -> Option<T>,
    ) -> Result<(T, u64), String> {
        let day = self.day;
        let file = self.dir.join(format!("history/v1/{day}/{id}.json"));
        if let Ok(Some((time, key, data))) = read_cache::<(u64, String, Value)>(&file)
            && key == id
            && let Some(age) = self.now.checked_sub(time)
            && age < ttl
            && let Some(value) = parse(&data)
        {
            return Ok((value, age));
        }
        if self.catalog.offline {
            return Err(format!("No usable offline history for {id} on {day}"));
        }
        let timeout = Duration::from_secs(self.catalog.config.network.timeout.into());
        let data = download(url, timeout)
            .ok_or_else(|| format!("Could not load history for {id} on {day}"))?;
        let value =
            parse(&data).ok_or_else(|| format!("No exact historical price for {id} on {day}"))?;
        if ttl > 0 {
            let write = || -> std::io::Result<()> {
                let _lock = lock_cache(&file)?;
                if let Some((time, key, _)) = read_cache::<(u64, String, Value)>(&file)?
                    && key == id
                    && time > self.now
                {
                    return Ok(());
                }
                save(&file, &serde_json::to_vec(&(self.now, id, data))?)
            };
            if let Err(e) = write() {
                eprintln!("Could not cache history for {id}: {e}");
            }
        }
        Ok((value, 0))
    }
}

pub(super) fn fiat(
    dir: &Path,
    now: u64,
    catalog: &Catalog,
    day: NaiveDate,
) -> Result<BTreeMap<String, Quote>, String> {
    let url = format!("{}&date={day}", frankfurter::RATES);
    let history = History {
        dir,
        catalog,
        now,
        day,
    };
    let (rates, age_seconds) =
        history.load("frankfurter", &url, catalog.config.cache.fiat_ttl, |data| {
            frankfurter::historical(data, now, catalog, day)
        })?;
    Ok(rates
        .into_iter()
        .map(|(code, rate)| {
            (
                code,
                Quote {
                    usd_price: rate.usd_price,
                    provider: Some(Provider::Frankfurter),
                    age_seconds,
                    stale: false,
                    observed_at: None,
                    effective_date: Some(day),
                },
            )
        })
        .collect())
}

pub(super) fn coin(
    dir: &Path,
    now: u64,
    catalog: &Catalog,
    day: NaiveDate,
    id: &str,
) -> Result<Quote, String> {
    if !catalog
        .config
        .providers
        .crypto
        .contains(&Provider::CoinPaprika)
    {
        return Err("Crypto history requires CoinPaprika in providers.crypto".into());
    }
    let midnight = day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    if midnight < 0 || now.saturating_sub(midnight as u64) > 365 * 86400 {
        return Err(format!(
            "CoinPaprika history for {id} on {day} is outside the last year"
        ));
    }
    let end = day.succ_opt().ok_or("Invalid history date")?;
    let url = format!(
        "https://api.coinpaprika.com/v1/tickers/{id}/historical?start={day}&end={end}&interval=1d&limit=1"
    );
    let history = History {
        dir,
        catalog,
        now,
        day,
    };
    let (usd_price, age_seconds) = history.load(
        &format!("coinpaprika-{id}"),
        &url,
        catalog.config.cache.crypto_ttl.min(300),
        |data| {
            let [row] = data.as_array()?.as_slice() else {
                return None;
            };
            let stamp = chrono::DateTime::parse_from_rfc3339(row["timestamp"].as_str()?).ok()?;
            if stamp.timestamp() != midnight || stamp.timestamp_subsec_nanos() != 0 {
                return None;
            }
            positive(row["price"].as_f64()?)
        },
    )?;
    Ok(Quote {
        usd_price,
        provider: Some(Provider::CoinPaprika),
        age_seconds,
        stale: false,
        observed_at: Some(midnight as u64),
        effective_date: Some(day),
    })
}
