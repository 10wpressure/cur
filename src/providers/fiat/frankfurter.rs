use super::{Rate, Snapshot, valid_date};
use crate::{catalog::Catalog, rates::positive};
use serde_json::Value;

pub const CATALOG: &str = "https://api.frankfurter.dev/v2/currencies";
pub const RATES: &str = "https://api.frankfurter.dev/v2/rates?base=USD";

pub(super) fn parse(data: &Value, now: u64, catalog: &Catalog) -> Option<Snapshot> {
    parse_rates(data, now, catalog, None)
}

pub fn historical(
    data: &Value,
    now: u64,
    catalog: &Catalog,
    day: chrono::NaiveDate,
) -> Option<Snapshot> {
    parse_rates(data, now, catalog, Some(day)).filter(|rates| !rates.is_empty())
}

fn parse_rates(
    data: &Value,
    now: u64,
    catalog: &Catalog,
    day: Option<chrono::NaiveDate>,
) -> Option<Snapshot> {
    let mut rates = Snapshot::new();
    for row in data.as_array()? {
        let code = row["quote"].as_str()?;
        // The USD table includes cryptocurrencies. Only catalog fiat IDs qualify.
        if code == "USD" || !catalog.has_fiat(code) {
            continue;
        }
        let date = row["date"].as_str()?;
        if row["base"] != "USD" || date.len() != 10 {
            return None;
        }
        let date = date.parse().ok()?;
        // Weekend tables can mix several publication days.
        if let Some(expected) = day {
            if date != expected {
                continue;
            }
        } else if !valid_date(date, now) {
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
