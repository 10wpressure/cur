mod catalog;
use catalog::{Catalog, Config};
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const USAGE: &str = "cur 0.5 btc eur | cur search sol | cur duplicates | cur update";

fn download(url: &str) -> Option<Value> {
    let out = Command::new("curl")
        .args([
            "-qfsS",
            "--compressed",
            "--max-time",
            "2",
            "--max-filesize",
            "8388608",
            url,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Asset<'a> {
    Fiat(&'a str),
    Coin(&'a str),
}

fn positive(v: f64) -> Option<f64> {
    (v.is_finite() && v > 0.).then_some(v)
}

impl Asset<'_> {
    fn usd_price(self, data: &Value) -> Option<f64> {
        match self {
            Self::Fiat(code) if data["base"] == "USD" && data["quote"] == code => {
                positive(1. / data["rate"].as_f64()?)
            }
            Self::Coin(id) if data["id"] == id => {
                positive(data["quotes"]["USD"]["price"].as_f64()?)
            }
            _ => None,
        }
    }

    fn fetch(self) -> Option<f64> {
        let url = match self {
            Self::Fiat(code) => format!("https://api.frankfurter.dev/v2/rate/USD/{code}"),
            Self::Coin(id) => format!("https://api.coinpaprika.com/v1/tickers/{id}?quotes=USD"),
        };
        self.usd_price(&download(&url)?)
    }

    // USD per unit and age in seconds if refresh failed.
    fn quote(
        self,
        dir: &Path,
        now: u64,
        fetch: impl FnOnce(Self) -> Option<f64>,
    ) -> Result<(f64, u64), String> {
        let (key, ttl) = match self {
            Self::Fiat("USD") => return Ok((1., 0)),
            Self::Fiat(code) => (code, 6 * 3600),
            Self::Coin(id) => (id, 300),
        };
        let kind = if matches!(self, Self::Coin(_)) {
            "coin"
        } else {
            "fiat"
        };
        let file = dir.join("rates").join(format!("{kind}-{key}.json"));
        let cached = fs::read(&file)
            .or_else(|_| fs::read(dir.join(format!("{key}.json")))) // Cache before rates/ was introduced.
            .ok()
            .and_then(|bytes| serde_json::from_slice::<(u64, f64)>(&bytes).ok())
            .and_then(|(time, price)| Some((positive(price)?, now.checked_sub(time)?)));
        if let Some((price, age)) = cached
            && age < ttl
        {
            return Ok((price, 0));
        }
        let Some(price) = fetch(self) else {
            return cached.ok_or_else(|| format!("No live or cached rate for {key}"));
        };
        if let Err(err) = save(&file, format!("[{now},{price}]").as_bytes()) {
            eprintln!("Could not cache the rate for {key}: {err}");
        }
        Ok((price, 0))
    }
}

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

fn convert(words: &[&str], dir: &Path, now: u64, catalog: &Catalog) -> Result<String, String> {
    let &[raw, from, to] = words else {
        return Err(USAGE.into());
    };
    let amount = raw.replace(',', ".").parse::<f64>().map_err(|_| USAGE)?;
    if !amount.is_finite()
        || amount < 0.
        || ![from, to]
            .iter()
            .all(|s| s.len() <= 64 && !s.chars().any(char::is_control))
    {
        return Err(USAGE.into());
    }
    let (from, to) = (from.to_ascii_uppercase(), to.to_ascii_uppercase());
    let (src, dst) = (catalog.resolve(&from)?, catalog.resolve(&to)?);
    if src == dst || amount == 0. {
        return Ok(format!("{raw} {from} = {amount} {to}"));
    }
    let (a, b) = thread::scope(|s| {
        let first = s.spawn(|| src.quote(dir, now, Asset::fetch));
        let second = dst.quote(dir, now, Asset::fetch);
        (first.join().unwrap(), second)
    });
    let ((x, age_x), (y, age_y)) = (a?, b?);
    let result = positive(amount * (x / y)).ok_or("Amount out of range")?;
    let result = number(result, matches!(dst, Asset::Fiat(_)));
    let age = age_x.max(age_y);
    let mut line = format!("{raw} {from} ≈ {result} {to}");
    if age > 0 {
        line.push_str(&format!(" · cached {} min ago", age / 60));
    }
    Ok(line)
}

fn xdg_dir(base: Option<PathBuf>, fallback: PathBuf) -> PathBuf {
    base.filter(|p| p.is_absolute())
        .unwrap_or(fallback)
        .join("cur")
}

fn run(input: &str, home: &Path, now: u64) -> Result<String, String> {
    let config_dir = xdg_dir(
        env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        home.join(".config"),
    );
    let dir = if cfg!(target_os = "macos") {
        home.join("Library/Caches/cur")
    } else {
        xdg_dir(
            env::var_os("XDG_CACHE_HOME").map(PathBuf::from),
            home.join(".cache"),
        )
    };
    let config = Config::read(&config_dir.join("config.toml"))?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn xdg_paths_require_an_absolute_base() {
        let fallback = PathBuf::from("/home/me/.config");
        for base in [None, Some("".into()), Some("relative".into())] {
            assert_eq!(xdg_dir(base, fallback.clone()), fallback.join("cur"));
        }
        assert_eq!(
            xdg_dir(Some("/custom".into()), fallback),
            Path::new("/custom/cur")
        );
    }

    #[test]
    fn provider_quotes_are_usd_per_unit() {
        let rub = Asset::Fiat("RUB");
        let sol = Asset::Coin("sol-solana");
        assert_eq!(
            rub.usd_price(&json!({"base":"USD","quote":"RUB","rate":80})),
            Some(0.0125)
        );
        assert_eq!(
            rub.usd_price(&json!({"base":"USD","quote":"RUB","rate":0})),
            None
        );
        assert_eq!(
            sol.usd_price(&json!({"id":"sol-solana","quotes":{"USD":{"price":14}}})),
            Some(14.)
        );
        assert_eq!(
            sol.usd_price(&json!({"id":"sol-binance-peg-sol","quotes":{"USD":{"price":14}}})),
            None
        );
    }

    #[test]
    fn conversion_and_cache() {
        let dir = env::temp_dir().join(format!("cur-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut catalog = Catalog::default();
        for id in [
            "btc-bitcoin",
            "eth-ethereum",
            "usdt-tether",
            "xmr-monero",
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
            catalog
                .resolve(code)
                .unwrap()
                .quote(&dir, 100, |_| Some(price))
                .unwrap();
        }
        let check = |s: &str| {
            convert(
                &s.split_whitespace().collect::<Vec<_>>(),
                &dir,
                101,
                &catalog,
            )
        };
        let run = |s| check(s).unwrap();
        assert_eq!(run("0.5 btc eur"), "0.5 BTC ≈ 31250 EUR");
        assert_eq!(run("500 usdt RUB"), "500 USDT ≈ 39600 RUB");
        assert_eq!(run("100 usd btc"), "100 USD ≈ 0.002 BTC");
        assert_eq!(run("1 eth btc"), "1 ETH ≈ 0.04 BTC");
        assert_eq!(run("100 usd rub"), "100 USD ≈ 8000 RUB");
        assert_eq!(run("0,01 USD BTC"), "0,01 USD ≈ 0.0000002 BTC");
        assert_eq!(run("0 btc usd"), "0 BTC = 0 USD");
        for bad in [
            "NaN btc eur",
            "1 btc",
            "1 ??? usd",
            "1 xxxx usd",
            "1 usd rub extra",
        ] {
            assert!(check(bad).is_err());
        }
        for (code, ttl) in [("BTC", 300), ("EUR", 21600)] {
            let asset = catalog.resolve(code).unwrap();
            let fresh = asset
                .quote(&dir, 99 + ttl, |_| panic!("unexpected fetch"))
                .unwrap();
            assert_eq!(
                asset.quote(&dir, 100 + ttl, |_| None).unwrap(),
                (fresh.0, ttl)
            );
            assert_eq!(asset.quote(&dir, 101 + ttl, |_| Some(3.)).unwrap(), (3., 0));
        }
        assert!(
            catalog
                .resolve("XMR")
                .unwrap()
                .quote(&dir, 101, |_| None)
                .is_err()
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
