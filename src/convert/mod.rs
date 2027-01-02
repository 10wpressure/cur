mod amount;

use crate::{
    USAGE,
    catalog::Catalog,
    providers::Provider,
    rates::{Asset, Quote, positive, quotes},
};
use serde::Serialize;
use std::{collections::BTreeSet, path::Path, time::Instant};

fn number(n: f64, fiat: bool) -> String {
    if n != 0. && !(1e-10..1e15).contains(&n) {
        return format!("{n:.6e}");
    }
    let digits = if n == 0. || n >= 1. {
        if fiat { 2 } else { 8 }
    } else {
        (5. - n.log10().floor()) as usize
    };
    format!("{n:.digits$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

#[derive(Serialize)]
pub struct Conversion {
    amount: f64,
    from: String,
    to: String,
    result: f64,
    from_quote: Option<Quote>,
    to_quote: Option<Quote>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sources: Vec<&'static str>,
    #[serde(skip)]
    pub text: String,
}

pub struct Query {
    raw: String,
    amount: f64,
    from: String,
    targets: Vec<String>,
    implicit: bool,
}

fn valid_symbol(symbol: &str) -> bool {
    // A leading dollar belongs to the ticker. Only a suffix on the amount denotes USD.
    let body = symbol.strip_prefix('$').unwrap_or(symbol);
    !body.is_empty()
        && symbol.len() <= 64
        && !body.contains(['$', '€', '₽', '¥', '£'])
        && !body.chars().any(|c| c.is_control() || c.is_whitespace())
}

pub fn validate_default(symbol: &str) -> Result<(), &'static str> {
    if valid_symbol(symbol)
        && !symbol.contains(['+', '*', '/', '(', ')'])
        && !symbol.starts_with('-')
        && !symbol.eq_ignore_ascii_case("to")
    {
        Ok(())
    } else {
        Err("config.toml: default_target must be one symbol")
    }
}

pub fn parse(words: &[&str], default_target: Option<&str>) -> Result<Query, String> {
    if words.is_empty() {
        return Err(USAGE.into());
    }
    let end = words
        .windows(2)
        .position(|pair| {
            !pair[0].ends_with(['+', '-', '*', '/', '('])
                && !pair[1].starts_with(['+', '-', '*', '/', ')'])
        })
        .map_or(words.len(), |i| i + 1);
    let raw = words[..end].join(" ");
    let args = &words[end..];
    let suffix = [('$', "USD"), ('€', "EUR"), ('₽', "RUB")]
        .into_iter()
        .find_map(|(sign, code)| raw.strip_suffix(sign).map(|amount| (amount, code)));
    let (raw, from, rest) = if let Some((amount, code)) = suffix {
        (amount, code, args)
    } else {
        let Some((&from, rest)) = args.split_first() else {
            return Err(USAGE.into());
        };
        (raw.as_str(), from, rest)
    };
    let rest = match rest {
        [word, targets @ ..] if word.eq_ignore_ascii_case("to") => {
            if targets.is_empty() {
                return Err("Expected a target after 'to'".into());
            }
            targets
        }
        _ => rest,
    };
    if from.eq_ignore_ascii_case("to") || rest.iter().any(|s| s.eq_ignore_ascii_case("to")) {
        return Err("Use 'to' once, between the source and target currencies".into());
    }
    if suffix.is_some() && rest.len() > 1 {
        return Err("Use one target after a currency sign or spell out the source ticker".into());
    }
    let implicit = rest.is_empty();
    let targets = if implicit {
        let to = default_target.ok_or(USAGE)?;
        validate_default(to)?;
        vec![to.to_ascii_uppercase()]
    } else {
        rest.iter().map(|s| s.to_ascii_uppercase()).collect()
    };
    let amount = amount::parse(raw)?;
    if args
        .iter()
        .any(|arg| arg.contains(['+', '*', '/', '(', ')']) || arg.starts_with('-'))
    {
        return Err("Put arithmetic before the source currency".into());
    }
    if !std::iter::once(from)
        .chain(targets.iter().map(String::as_str))
        .all(valid_symbol)
    {
        return Err(USAGE.into());
    }
    Ok(Query {
        raw: if raw.replace(',', ".").parse::<f64>().is_ok() {
            raw.to_owned()
        } else {
            number(amount, false)
        },
        amount,
        from: from.to_ascii_uppercase(),
        targets,
        implicit,
    })
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Item {
    Success(Conversion),
    Failure { to: String, error: String },
}

impl Item {
    pub fn text(self) -> String {
        match self {
            Self::Success(c) => c.text,
            Self::Failure { to, error } => format!("{to}: {error}"),
        }
    }
}

pub fn convert(
    Query {
        raw,
        amount,
        from,
        targets,
        implicit,
    }: Query,
    dir: &Path,
    now: u64,
    catalog: &Catalog,
    start: Instant,
    date: Option<chrono::NaiveDate>,
) -> Result<Vec<Item>, String> {
    let src = catalog.resolve(&from)?;
    let destinations: Vec<_> = targets
        .iter()
        .map(|to| {
            catalog.resolve(to).map_err(|err| {
                if implicit {
                    format!("config.toml: default_target: {err}")
                } else {
                    err
                }
            })
        })
        .collect();
    let needs_price = |dst| src != dst && amount != 0.;
    let mut assets = BTreeSet::new();
    for &dst in destinations.iter().flatten() {
        if needs_price(dst) {
            assets.extend([src, dst]);
        }
    }
    let prices = quotes(&assets, dir, now, catalog, start, date);
    let single = targets.len() == 1;
    let mut results = Vec::with_capacity(targets.len());
    for (to, dst) in targets.into_iter().zip(destinations) {
        let pair = dst.and_then(|dst| {
            let rates = if needs_price(dst) {
                Some((prices[&src].clone()?, prices[&dst].clone()?))
            } else {
                None
            };
            conversion(&raw, amount, from.clone(), to.clone(), dst, rates, now)
        });
        results.push(match pair {
            Ok(c) => Item::Success(c),
            Err(error) if single => return Err(error),
            Err(error) => Item::Failure { to, error },
        });
    }
    Ok(results)
}

fn conversion(
    raw: &str,
    amount: f64,
    from: String,
    to: String,
    dst: Asset,
    rates: Option<(Quote, Quote)>,
    now: u64,
) -> Result<Conversion, String> {
    let Some((a, b)) = rates else {
        return Ok(Conversion {
            text: format!("{raw} {from} = {amount} {to}"),
            amount,
            from,
            to,
            result: amount,
            from_quote: None,
            to_quote: None,
            sources: Vec::new(),
        });
    };
    let result = positive(amount * (a.usd_price / b.usd_price)).ok_or("Amount out of range")?;
    let rounded = number(result, matches!(dst, Asset::Fiat(_)));

    let mut line = format!("{raw} {from} ≈ {rounded} {to}");
    if [a, b]
        .iter()
        .any(|q| q.provider == Some(Provider::CoinGecko))
    {
        line.push_str(" · CoinGecko");
    }
    let mut sources = Vec::new();
    for quote in [a, b] {
        let source = match quote.provider {
            Some(Provider::Frankfurter) if quote.effective_date.is_some() => "Frankfurter",
            Some(Provider::CoinPaprika) if quote.effective_date.is_some() => {
                "Powered by CoinPaprika https://coinpaprika.com (00:00 UTC)"
            }
            Some(Provider::CoinPaprika) => crate::providers::coinpaprika::CREDIT,
            Some(Provider::Cbr) => "via https://www.cbr.ru/",
            Some(Provider::Ecb) => "derived from ECB",
            _ => continue,
        };
        if !sources.contains(&source) {
            // Keep the launcher result compact. Help and doctor carry the catalog credit.
            if quote.provider != Some(Provider::CoinPaprika) || quote.effective_date.is_some() {
                line.push_str(" · ");
                line.push_str(source);
            }
            sources.push(source);
        }
    }
    if let Some(age) = [a, b]
        .iter()
        .filter(|q| q.stale)
        .map(|q| q.age_seconds)
        .max()
    {
        line.push_str(&format!(" · cached {} min ago", age / 60));
    }
    if let Some(observed) = [a, b]
        .iter()
        .filter(|q| q.stale)
        .filter_map(|q| q.observed_at)
        .min()
    {
        line.push_str(&format!(
            " · price updated {} min ago",
            now.saturating_sub(observed) / 60
        ));
    }
    Ok(Conversion {
        amount,
        from,
        to,
        result,
        from_quote: Some(a),
        to_quote: Some(b),
        sources,
        text: line,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs};

    #[test]
    fn converts_using_cached_rates() {
        let dir = env::temp_dir().join(format!("cur-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("rates")).unwrap();
        let mut catalog = Catalog::default();
        for id in [
            "btc-bitcoin",
            "eth-ethereum",
            "usdt-tether",
            "fiat:USD",
            "fiat:RUB",
            "fiat:EUR",
        ] {
            let symbol = id
                .strip_prefix("fiat:")
                .unwrap_or_else(|| id.split('-').next().unwrap());
            catalog
                .entries
                .insert(symbol.to_ascii_uppercase(), vec![id.into()]);
        }
        for (code, price) in [
            ("BTC", 50000.),
            ("ETH", 2000.),
            ("USDT", 0.99),
            ("RUB", 0.0125),
            ("EUR", 0.8),
        ] {
            let name = match catalog.resolve(code).unwrap() {
                Asset::Coin(id) => format!("coin-{id}"),
                Asset::Fiat(id) => format!("fiat-{id}"),
            };
            fs::write(
                dir.join(format!("rates/{name}.json")),
                format!("[100,{price}]"),
            )
            .unwrap();
        }
        let check = |s: &str| {
            convert(
                parse(&s.split_whitespace().collect::<Vec<_>>(), None)?,
                &dir,
                101,
                &catalog,
                Instant::now(),
                None,
            )
        };
        let run = |s| check(s).unwrap().pop().unwrap().text();
        assert_eq!(run("0.5 btc eur"), "0.5 BTC ≈ 31250 EUR");
        assert_eq!(run("500 usdt RUB"), "500 USDT ≈ 39600 RUB");
        assert_eq!(run("100 usd btc"), "100 USD ≈ 0.002 BTC");
        assert_eq!(run("1 eth btc"), "1 ETH ≈ 0.04 BTC");
        assert_eq!(run("100 usd rub"), "100 USD ≈ 8000 RUB");
        assert_eq!(run("0,01 USD BTC"), "0,01 USD ≈ 0.0000002 BTC");
        assert_eq!(run("0 btc usd"), "0 BTC = 0 USD");
        for bad in ["NaN btc eur", "1 btc", "1 ??? usd", "1 xxxx usd"] {
            assert!(check(bad).is_err());
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
