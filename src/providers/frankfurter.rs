use crate::{
    catalog::Catalog,
    io::{download, save},
    rates::positive,
};
use chrono::{DateTime, NaiveDate};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path};

pub const CATALOG: &str = "https://api.frankfurter.dev/v2/currencies";
const RATES: &str = "https://api.frankfurter.dev/v2/rates?base=USD";
const CACHE: &str = "rates/frankfurter.json";

#[derive(Clone, Copy, Deserialize, Serialize)]
pub struct Rate {
    pub downloaded: u64,
    date: NaiveDate,
    pub usd_price: f64,
}

pub type Snapshot = BTreeMap<String, Rate>;

fn valid_date(date: NaiveDate, downloaded: u64) -> bool {
    i64::try_from(downloaded)
        .ok()
        .and_then(|t| DateTime::from_timestamp(t, 0))
        .is_some_and(|time| date >= DateTime::UNIX_EPOCH.date_naive() && date <= time.date_naive())
}

pub fn cached(dir: &Path, now: u64) -> Snapshot {
    let mut rates: Snapshot = fs::read(dir.join(CACHE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    rates.retain(|_, r| {
        r.downloaded <= now && valid_date(r.date, r.downloaded) && positive(r.usd_price).is_some()
    });
    rates
}

fn parse(data: &Value, now: u64, catalog: &Catalog) -> Option<Snapshot> {
    let mut rates = Snapshot::new();
    for row in data.as_array()? {
        let code = row["quote"].as_str()?;
        // The USD table includes cryptocurrencies. Only catalog fiat IDs qualify.
        if code == "USD"
            || !catalog
                .entries
                .get(code)
                .is_some_and(|ids| ids.iter().any(|id| id.strip_prefix("fiat:") == Some(code)))
        {
            continue;
        }
        let date = row["date"].as_str()?;
        if row["base"] != "USD" || date.len() != 10 {
            return None;
        }
        let date = date.parse().ok()?;
        if !valid_date(date, now) {
            return None;
        }
        let rate = Rate {
            downloaded: now,
            date,
            usd_price: positive(1. / row["rate"].as_f64()?)?,
        };
        if rates.insert(code.to_owned(), rate).is_some() {
            return None;
        }
    }
    Some(rates)
}

pub fn refresh(dir: &Path, now: u64, catalog: &Catalog, cached: &Snapshot) -> Option<Snapshot> {
    let data = download(RATES, catalog.config.network.timeout)?;
    let mut rates = parse(&data, now, catalog)?;
    // A partial or lagging response must not renew or lose the previous observations.
    rates.retain(|code, new| cached.get(code).is_none_or(|old| new.date >= old.date));
    if rates.is_empty() {
        return None;
    }
    let merged: BTreeMap<_, _> = cached.iter().chain(&rates).collect();
    if let Err(err) = save(&dir.join(CACHE), &serde_json::to_vec(&merged).ok()?) {
        eprintln!("Could not cache Frankfurter rates: {err}");
    }
    Some(rates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_invalid_or_duplicate_fiat_rows() {
        let mut catalog = Catalog::default();
        catalog
            .entries
            .insert("EUR".into(), vec!["fiat:EUR".into()]);
        let now = 1704326400; // 2024-01-04 UTC
        let row = json!({"base":"USD","quote":"EUR","date":"2024-01-03","rate":0.8});
        let parse_rows = |rows| parse(&rows, now, &catalog);
        assert_eq!(parse_rows(json!([row])).unwrap()["EUR"].usd_price, 1.25);
        assert!(parse_rows(json!([row, row])).is_none());
        for (key, value) in [
            ("base", json!("GBP")),
            ("rate", json!(0)),
            ("rate", json!(-1)),
            ("rate", json!(1e-310)),
            ("date", json!("2023-02-29")),
            ("date", json!("2024-01-05")),
            ("date", Value::Null),
        ] {
            let mut invalid = row.clone();
            invalid[key] = value;
            assert!(parse_rows(json!([invalid])).is_none());
        }
    }
}
