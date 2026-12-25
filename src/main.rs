use serde_json::Value;
use std::{
    env, fs,
    path::Path,
    process::Command,
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const USAGE: &str = "Usage: cur 0.5 btc eur";
const FIAT: &str = "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BHD BIF BMD BND BOB BRL BSD
BTN BWP BYN BZD CAD CDF CHF CLP CNY COP CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP
GEL GHS GIP GMD GNF GTQ GYD HKD HNL HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW
KRW KWD KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD
NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP
SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY TTD TWD TZS UAH UGX USD UYU UZS VES VND VUV
WST XAF XCD XCG XDR XOF XPF YER ZAR ZMW ZWG";

// Pin IDs because several unrelated tokens can share a ticker.
const COINS: &str = "btc-bitcoin eth-ethereum usdt-tether usdc-usd-coin bnb-binance-coin xrp-xrp
sol-solana trx-tron hype-hyperliquid zec-zcash doge-dogecoin xmr-monero usds-usds link-chainlink
wbtc-wrapped-bitcoin ada-cardano usde-ethena-usde dai-dai xlm-stellar bch-bitcoin-cash weth-weth
ltc-litecoin near-near-protocol xaut-tether-gold uni-uniswap avax-avalanche sui-sui shib-shiba-inu
pepe-pepe paxg-pax-gold algo-algorand dot-polkadot icp-internet-computer etc-ethereum-classic
arb-arbitrum pol-polygon-ecosystem-token fil-filecoin atom-cosmos apt-aptos trump-official-trump
fdusd-first-digital-usd op-optimism zro-layerzero eos-eos busd-binance-usd";

#[derive(Clone, Copy)]
enum Asset<'a> {
    Fiat(&'a str),
    Coin(&'static str),
}

fn asset(code: &str) -> Result<Asset<'_>, String> {
    if FIAT.split_whitespace().any(|s| s == code) {
        return Ok(Asset::Fiat(code));
    }
    COINS
        .split_whitespace()
        .find(|id| id.split_once('-').unwrap().0.eq_ignore_ascii_case(code))
        .map(Asset::Coin)
        .ok_or_else(|| format!("Unknown or ambiguous symbol: {code}"))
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
        let out = Command::new("/usr/bin/curl")
            .args(["-qfsS", "--max-time", "2", "--max-filesize", "65536", &url])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        self.usd_price(&serde_json::from_slice(&out.stdout).ok()?)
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
        let file = dir.join(format!("{key}.json"));
        let cached = fs::read(&file)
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
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        if let Err(err) = fs::create_dir_all(dir)
            .and_then(|_| fs::write(&tmp, format!("[{now},{price}]")))
            .and_then(|_| fs::rename(&tmp, &file))
        {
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

fn convert(input: &str, dir: &Path, now: u64) -> Result<String, String> {
    let mut parts = input.split_whitespace();
    let (Some(raw), Some(from), Some(to), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(USAGE.into());
    };
    let amount = raw.replace(',', ".").parse::<f64>().map_err(|_| USAGE)?;
    if !amount.is_finite()
        || amount < 0.
        || ![from, to]
            .iter()
            .all(|s| s.len() <= 10 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
    {
        return Err(USAGE.into());
    }
    let (from, to) = (from.to_ascii_uppercase(), to.to_ascii_uppercase());
    let (src, dst) = (asset(&from)?, asset(&to)?);
    if from == to || amount == 0. {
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

fn main() {
    let input = env::args().skip(1).collect::<Vec<_>>().join(" ");
    let Some(home) = env::home_dir() else {
        println!("Home directory unavailable");
        return;
    };
    let dir = home.join("Library/Caches/vorssaint-cur");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    println!("{}", convert(&input, &dir, now).unwrap_or_else(|msg| msg));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_quotes_are_usd_per_unit() {
        let rub = asset("RUB").unwrap();
        let sol = asset("SOL").unwrap();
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
        assert!(asset("TON").is_err());
    }

    #[test]
    fn conversion_and_cache() {
        let dir = env::temp_dir().join(format!("cur-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        for (code, price) in [
            ("BTC", 50000.),
            ("ETH", 2000.),
            ("USDT", 0.99),
            ("RUB", 0.0125),
            ("EUR", 0.8),
        ] {
            asset(code)
                .unwrap()
                .quote(&dir, 100, |_| Some(price))
                .unwrap();
        }
        let run = |s| convert(s, &dir, 101).unwrap();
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
            assert!(convert(bad, &dir, 101).is_err());
        }
        for (code, ttl) in [("BTC", 300), ("EUR", 21600)] {
            let asset = asset(code).unwrap();
            let fresh = asset
                .quote(&dir, 99 + ttl, |_| panic!("unexpected fetch"))
                .unwrap();
            assert_eq!(
                asset.quote(&dir, 100 + ttl, |_| None).unwrap(),
                (fresh.0, ttl)
            );
            assert_eq!(asset.quote(&dir, 101 + ttl, |_| Some(3.)).unwrap(), (3., 0));
        }
        assert!(asset("XMR").unwrap().quote(&dir, 101, |_| None).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
