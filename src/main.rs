mod catalog;
mod config;
mod convert;
mod io;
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
    if catalog.stale {
        if force {
            return Err("Catalog refresh incomplete. Using cached data.".into());
        }
        output.push_str(" · using stale catalog data");
    }
    Ok(output)
}

fn main() {
    let input = env::args().skip(1).collect::<Vec<_>>().join(" ");
    if matches!(input.as_str(), "-h" | "--help") {
        println!("{USAGE}");
        return;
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
