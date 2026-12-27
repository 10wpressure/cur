mod catalog;
mod config;
mod convert;
mod io;
mod providers;
mod rates;

use catalog::Catalog;
use config::Config;
use convert::convert;
use std::{
    env,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const USAGE: &str = "cur 0.5 btc eur | cur search sol | cur duplicates | cur update";
const HELP: &str = "Convert fiat currencies, metals and cryptocurrencies.

Usage
  cur <amount> <from> <to>   Convert an amount using USD cross rates
  cur search <symbol-or-id>  Find currencies and their provider IDs
  cur duplicates             List symbols shared by multiple assets
  cur update                 Refresh both catalogs

Options
  -h, --help                 Show this help
  -V, --version              Show the installed version

Examples
  cur 0.5 btc eur
  cur '100 usd eth'
  cur search sol

Symbols are case-insensitive. Use a decimal point or comma.
Edit ~/.config/cur/config.toml or $XDG_CONFIG_HOME/cur/config.toml.";

fn run(input: &str, home: &Path, now: u64) -> Result<String, String> {
    let dir = config::cache_dir(home);
    let config = Config::read(&config::config_file(home))?;
    let words: Vec<_> = input.split_whitespace().collect();
    let force = matches!(words.as_slice(), ["update"]);
    if !matches!(
        words.as_slice(),
        ["update"] | ["duplicates"] | ["search", _] | [_, _, _]
    ) {
        return Err(USAGE.into());
    }
    let catalog = Catalog::open(&dir, now, force, config)?;
    let mut output = match words.as_slice() {
        ["update"] => format!("Catalogs updated · {} symbols", catalog.entries.len()),
        ["duplicates"] => catalog.list(None),
        ["search", query] => catalog.list(Some(&query.to_ascii_uppercase())),
        _ => convert(&words, &dir, now, &catalog)?,
    };
    for warning in &catalog.warnings {
        output.push_str(" · ");
        output.push_str(warning);
    }
    Ok(output)
}

fn main() {
    let input = env::args().skip(1).collect::<Vec<_>>().join(" ");
    match input.trim() {
        "-h" | "--help" => return println!("{HELP}"),
        "-V" | "--version" => return println!("cur {}", env!("CARGO_PKG_VERSION")),
        _ => {}
    }
    let Some(home) = env::home_dir() else {
        println!("Home directory unavailable");
        return;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    match run(&input, &home, now) {
        Ok(text) => println!("{text}"),
        Err(msg) => {
            println!("{msg}");
            std::process::exit(1);
        }
    }
}
