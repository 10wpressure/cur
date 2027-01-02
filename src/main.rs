mod catalog;
mod config;
mod convert;
mod doctor;
mod io;
mod providers;
mod rates;

use catalog::{Catalog, Mode};
use chrono::{DateTime, NaiveDate};
use config::Config;
use convert::{Item, convert};
use serde::Serialize;
use serde_json::json;
use std::{
    env,
    path::Path,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

const USAGE: &str = "cur 0.5 btc eur | cur search sol | cur duplicates | cur update";
const HELP: &str = "Convert fiat currencies, metals and cryptocurrencies.

Usage
  cur <amount> <from> [to] <target> [target ...]  Convert using USD cross rates
  cur <amount> <from>        Use default_target from config.toml
  cur search <symbol-or-id>  Find currencies and their provider IDs
  cur duplicates             List symbols shared by multiple assets
  cur update                 Refresh both catalogs
  cur doctor                 Inspect local settings and cache without network access

Options
  --date YYYY-MM-DD          Use a completed UTC day (conversions only)
  --offline                  Use cached data only. Incompatible with update
  --json                     Write one JSON object to stdout
  -h, --help                 Show this help
  -V, --version              Show the installed version

Examples
  cur 0.5 btc eur
  cur '100 usd eth'
  cur '(100 + 50) * 2 pln usdt'
  cur '20+4,5 usdt to pln'
  cur '100+50 pln to usdt --date 2026-06-15'
  cur '100$ rub'             $ means USD, € means EUR, ₽ means RUB
  cur 100 usd eur rub pln    PLN defaults to Polish zlotys
  cur '0.2 gram usd rub btc'
  cur search sol
  cur --offline 0.2 gram rub
  cur --offline search btc
  cur --json 100 usd btc

Symbols are case-insensitive. Use a decimal point or comma.
Edit ~/.config/cur/config.toml or $XDG_CONFIG_HOME/cur/config.toml.

Crypto catalog and prices: Powered by CoinPaprika https://coinpaprika.com
Keyless personal use only. Cached estimates are not executable prices.";

#[derive(Serialize)]
struct Response<'a, T> {
    command: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    requested_date: Option<NaiveDate>,
    warnings: &'a [String],
    #[serde(flatten)]
    data: T,
}

impl<T: Serialize> Response<'_, T> {
    fn render(self, json: bool, text: impl FnOnce(T) -> String) -> Result<String, String> {
        if json {
            return serde_json::to_string(&self).map_err(|e| e.to_string());
        }
        let mut output = text(self.data);
        if let Some(day) = self.requested_date {
            output.insert_str(0, &format!("{day} · "));
        }
        for warning in self.warnings {
            output.push_str(" · ");
            output.push_str(warning);
        }
        Ok(output)
    }
}

fn run(
    mut args: Vec<&str>,
    json: bool,
    offline: bool,
    home: &Path,
    now: u64,
) -> Result<(String, bool), String> {
    let requested_date = if let Some(index) = args.iter().position(|s| *s == "--date") {
        let usage = "Expected --date YYYY-MM-DD for a completed UTC day";
        let raw = *args.get(index + 1).ok_or(usage)?;
        let day = raw.parse::<NaiveDate>().map_err(|_| usage)?;
        let today = DateTime::from_timestamp(now as i64, 0)
            .ok_or("Invalid system clock")?
            .date_naive();
        if raw.len() != 10 || day.to_string() != raw || day >= today || raw.starts_with("0000") {
            return Err(usage.into());
        }
        args.drain(index..=index + 1);
        if args.contains(&"--date") {
            return Err("Specify --date only once".into());
        }
        if matches!(
            args.first(),
            Some(&("update" | "doctor" | "search" | "duplicates"))
        ) {
            return Err("--date is only supported for conversions".into());
        }
        Some(day)
    } else {
        None
    };
    let words = args.as_slice();
    if let Some(flag) = words.iter().find(|s| {
        s.starts_with("--")
            || (s.starts_with('-') && s.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic))
    }) {
        return Err(format!("Unknown option {flag}. Run cur --help"));
    }
    if offline && words == ["update"] {
        return Err("Cannot update catalogs with --offline".into());
    }
    let mode = if offline { Mode::Offline } else { Mode::Normal };
    let mut success = true;
    let dir = config::cache_dir(home);
    let file = config::config_file(home);
    if words == ["doctor"] {
        return doctor::run(&file, &dir, now, json);
    }
    let config = Config::read(&file)?;
    let output = match words {
        ["update"] => {
            let catalog = Catalog::open(&dir, now, Mode::Refresh, config)?;
            let symbols = catalog.entries.len();
            Response {
                command: "update",
                requested_date,
                warnings: &catalog.warnings,
                data: json!({"symbols":symbols}),
            }
            .render(json, |_| format!("Catalogs updated · {symbols} symbols"))
        }
        ["duplicates"] | ["search", _] => {
            let catalog = Catalog::open(&dir, now, mode, config)?;
            let search = words.get(1).map(|s| s.to_ascii_uppercase());
            Response {
                command: words[0],
                requested_date,
                warnings: &catalog.warnings,
                data: catalog.list(search.as_deref()),
            }
            .render(json, |listing| listing.text())
        }
        _ => {
            let query = convert::parse(words, config.default_target.as_deref())?;
            let start = Instant::now();
            let catalog = Catalog::open(&dir, now, mode, config)?;
            let mut results = convert(query, &dir, now, &catalog, start, requested_date)?;
            let warnings = &catalog.warnings;
            if results.len() == 1 {
                Response {
                    command: "convert",
                    requested_date,
                    warnings,
                    data: results.pop().unwrap(),
                }
                .render(json, Item::text)
            } else {
                #[derive(Serialize)]
                struct Batch {
                    results: Vec<Item>,
                }
                success = results.iter().all(|item| matches!(item, Item::Success(_)));
                Response {
                    command: "convert",
                    requested_date,
                    warnings,
                    data: Batch { results },
                }
                .render(json, |batch| {
                    batch
                        .results
                        .into_iter()
                        .map(Item::text)
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
            }
        }
    }?;
    Ok((output, success))
}

fn main() {
    let input = env::args().skip(1).collect::<Vec<_>>().join(" ");
    let mut words: Vec<_> = input.split_whitespace().collect();
    let json = words.contains(&"--json");
    let offline = words.contains(&"--offline");
    words.retain(|&word| !matches!(word, "--json" | "--offline"));
    let result = match words.as_slice() {
        ["-h" | "--help"] => Ok((
            if json {
                json!({"help":HELP}).to_string()
            } else {
                HELP.to_string()
            },
            true,
        )),
        ["-V" | "--version"] => {
            let version = env!("CARGO_PKG_VERSION");
            Ok((
                if json {
                    json!({"version":version}).to_string()
                } else {
                    format!("cur {version}")
                },
                true,
            ))
        }
        _ => env::home_dir()
            .ok_or_else(|| "Home directory unavailable".to_owned())
            .and_then(|home| {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                run(words, json, offline, &home, now)
            }),
    };
    match result {
        Ok((text, success)) => {
            println!("{text}");
            if !success {
                std::process::exit(1);
            }
        }
        Err(msg) => {
            if json {
                println!("{}", json!({"error":msg}));
            } else {
                println!("{msg}");
            }
            std::process::exit(1)
        }
    }
}
