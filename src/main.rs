mod catalog;
mod config;
mod convert;
mod io;
mod providers;
mod rates;

use catalog::Catalog;
use config::Config;
use convert::convert;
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
  cur <amount> <from> <to>   Convert an amount using USD cross rates
  cur <amount> <from>        Use default_target from config.toml
  cur search <symbol-or-id>  Find currencies and their provider IDs
  cur duplicates             List symbols shared by multiple assets
  cur update                 Refresh both catalogs

Options
  --json                     Write one JSON object to stdout
  -h, --help                 Show this help
  -V, --version              Show the installed version

Examples
  cur 0.5 btc eur
  cur '100 usd eth'
  cur search sol
  cur --json 100 usd btc

Symbols are case-insensitive. Use a decimal point or comma.
Edit ~/.config/cur/config.toml or $XDG_CONFIG_HOME/cur/config.toml.";

#[derive(Serialize)]
struct Response<'a, T> {
    command: &'a str,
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
        for warning in self.warnings {
            output.push_str(" · ");
            output.push_str(warning);
        }
        Ok(output)
    }
}

fn run(words: &[&str], json: bool, home: &Path, now: u64) -> Result<String, String> {
    let dir = config::cache_dir(home);
    let config = Config::read(&config::config_file(home))?;
    match words {
        ["update"] => {
            let catalog = Catalog::open(&dir, now, true, config)?;
            let symbols = catalog.entries.len();
            Response {
                command: "update",
                warnings: &catalog.warnings,
                data: json!({"symbols":symbols}),
            }
            .render(json, |_| format!("Catalogs updated · {symbols} symbols"))
        }
        ["duplicates"] | ["search", _] => {
            let catalog = Catalog::open(&dir, now, false, config)?;
            let search = words.get(1).map(|s| s.to_ascii_uppercase());
            Response {
                command: words[0],
                warnings: &catalog.warnings,
                data: catalog.list(search.as_deref()),
            }
            .render(json, |listing| listing.text())
        }
        _ => {
            let query = convert::parse(words, config.default_target.as_deref())?;
            let start = Instant::now();
            let catalog = Catalog::open(&dir, now, false, config)?;
            Response {
                command: "convert",
                warnings: &catalog.warnings,
                data: convert(query, &dir, now, &catalog, start)?,
            }
            .render(json, |conversion| conversion.text)
        }
    }
}

fn main() {
    let input = env::args().skip(1).collect::<Vec<_>>().join(" ");
    let mut words: Vec<_> = input.split_whitespace().collect();
    let json = words.contains(&"--json");
    words.retain(|&word| word != "--json");
    let result = match words.as_slice() {
        ["-h" | "--help"] => Ok(if json {
            json!({"help":HELP}).to_string()
        } else {
            HELP.to_string()
        }),
        ["-V" | "--version"] => {
            let version = env!("CARGO_PKG_VERSION");
            Ok(if json {
                json!({"version":version}).to_string()
            } else {
                format!("cur {version}")
            })
        }
        _ => env::home_dir()
            .ok_or_else(|| "Home directory unavailable".to_owned())
            .and_then(|home| {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                run(&words, json, &home, now)
            }),
    };
    match result {
        Ok(text) => println!("{text}"),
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
