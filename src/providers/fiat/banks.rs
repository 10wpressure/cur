use super::{Rate, Snapshot};
use crate::rates::positive;
use chrono::{Datelike, NaiveDate};
use roxmltree::Document;
use std::collections::BTreeMap;

pub const ECB: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";

pub fn cbr_url(day: NaiveDate) -> String {
    // The undated endpoint can already contain tomorrow's rates.
    format!(
        "https://www.cbr.ru/scripts/XML_daily_eng.asp?date_req={:02}/{:02}/{}",
        day.day(),
        day.month(),
        day.year()
    )
}

fn insert(values: &mut BTreeMap<String, f64>, code: &str, value: f64) -> Option<()> {
    if code.len() != 3
        || !code.bytes().all(|b| b.is_ascii_uppercase())
        || values.insert(code.into(), positive(value)?).is_some()
    {
        return None;
    }
    Some(())
}

fn normalize(mut values: BTreeMap<String, f64>, date: NaiveDate, now: u64) -> Option<Snapshot> {
    let usd = values.remove("USD")?;
    values
        .into_iter()
        .map(|(code, value)| {
            Some((
                code,
                Rate {
                    downloaded: now,
                    date,
                    usd_price: positive(value / usd)?,
                },
            ))
        })
        .collect()
}

pub fn cbr(data: &[u8], now: u64) -> Option<Snapshot> {
    let xml =
        encoding_rs::WINDOWS_1251.decode_without_bom_handling_and_without_replacement(data)?;
    let doc = Document::parse(&xml).ok()?;
    let root = doc.root_element();
    if !root.has_tag_name("ValCurs") {
        return None;
    }
    let date = NaiveDate::parse_from_str(root.attribute("Date")?, "%d.%m.%Y").ok()?;
    let mut rub = BTreeMap::from([("RUB".into(), 1.)]);
    for row in root.children().filter(|n| n.has_tag_name("Valute")) {
        let field = |name: &str| row.children().find(|n| n.has_tag_name(name))?.text();
        let nominal = field("Nominal")?.parse::<u32>().ok()?;
        let value = field("Value")?.replace(',', ".").parse::<f64>().ok()?;
        insert(&mut rub, field("CharCode")?, value / f64::from(nominal))?;
    }
    normalize(rub, date, now)
}

pub fn ecb(data: &[u8], now: u64) -> Option<Snapshot> {
    const NS: &str = "http://www.ecb.int/vocabulary/2002-08-01/eurofxref";
    let doc = Document::parse(std::str::from_utf8(data).ok()?).ok()?;
    let mut days = doc
        .descendants()
        .filter(|n| n.has_tag_name((NS, "Cube")) && n.has_attribute("time"));
    let day = days.next()?;
    if days.next().is_some() {
        return None;
    }
    let date = day.attribute("time")?.parse().ok()?;
    let mut eur = BTreeMap::from([("EUR".into(), 1.)]);
    for row in day.children().filter(|n| n.has_tag_name((NS, "Cube"))) {
        let units = row.attribute("rate")?.parse::<f64>().ok()?;
        // ECB publishes units per EUR. Normalize EUR per unit like RUB per unit above.
        insert(&mut eur, row.attribute("currency")?, 1. / units)?;
    }
    normalize(eur, date, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_valid_bank_quotes_and_a_unique_usd_anchor() {
        let row =
            "<Valute><CharCode>USD</CharCode><Nominal>10</Nominal><Value>801,25</Value></Valute>";
        let parse = |rows: &str| {
            cbr(
                format!(r#"<ValCurs Date="04.01.2024">{rows}</ValCurs>"#).as_bytes(),
                1704326400,
            )
        };
        assert_eq!(parse(row).unwrap()["RUB"].usd_price, 1. / 80.125);
        assert!(parse(&row.repeat(2)).is_none());
        for invalid in [
            row.replace("USD", "EUR"),
            row.replace("10", "0"),
            row.replace("801,25", "NaN"),
            row.replace("USD", "RUB"),
        ] {
            assert!(parse(&invalid).is_none());
        }
        let xml = r#"<Cube xmlns="http://www.ecb.int/vocabulary/2002-08-01/eurofxref" time="2024-01-04"><Cube currency="USD" rate="1.2"/></Cube>"#;
        assert!(ecb(xml.as_bytes(), 1704326400).is_some());
        for invalid in [
            xml.replace("USD", "PLN"),
            xml.replace("1.2", "0"),
            xml.replace("2024-01-04", "2024-02-30"),
            xml.replace("eurofxref", "other"),
        ] {
            assert!(ecb(invalid.as_bytes(), 1704326400).is_none());
        }
    }
}
