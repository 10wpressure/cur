use std::{env, fs, path::PathBuf, process::Command};

struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Self {
        let root = env::temp_dir().join(format!("cur-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join(".config/cur")).unwrap();
        let home = Self(root);
        fs::create_dir_all(home.cache().join("rates")).unwrap();
        home
    }

    fn cache(&self) -> PathBuf {
        self.0.join(if cfg!(target_os = "macos") {
            "Library/Caches/cur"
        } else {
            ".cache/cur"
        })
    }

    fn config(&self, text: &str) {
        fs::write(self.0.join(".config/cur/config.toml"), text).unwrap();
    }

    fn track_requests(&self) {
        self.mock_curl("exit 28");
    }

    fn mock_curl(&self, response: &str) {
        use std::os::unix::fs::PermissionsExt;
        let curl = self.0.join("curl");
        fs::write(
            &curl,
            format!(
                r#"#!/bin/sh
for url do :; done
echo "$url" >> "$HOME/requests"
{response}
"#
            ),
        )
        .unwrap();
        fs::set_permissions(curl, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn seed(&self, file: &str, payload: &str) {
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
        fs::write(self.cache().join(file), format!("[{now},{payload}]")).unwrap();
    }

    fn run(&self, query: &str, success: bool) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_cur"))
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", &self.0)
            .arg(query)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{query}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

const COINS: &str = r#"[{"symbol":"BTC","id":"btc-bitcoin"},{"symbol":"ETH","id":"eth-ethereum"},{"symbol":"RON","id":"ron-ronin-token"}]"#;
const FIAT: &str = r#"[{"symbol":"USD","id":"fiat:USD"},{"symbol":"EUR","id":"fiat:EUR"}]"#;

#[test]
fn help_and_version_need_no_config_or_network() {
    let home = Home::new("help");
    home.config("broken = [");
    let help = home.run("--help", true);
    assert_eq!(home.run("-h", true), help);
    for word in ["search", "duplicates", "update", "config.toml", "btc eur"] {
        assert!(help.contains(word));
    }
    for flag in ["-V", "--version"] {
        assert_eq!(
            home.run(flag, true),
            format!("cur {}", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn invalid_input_never_loads_catalogs() {
    let home = Home::new("invalid");
    home.track_requests();
    for amount in ["abc", "-1", "NaN", "inf", "1e999"] {
        let query = format!("{amount} usd btc");
        let error = home.run(&query, false);
        assert!(error.contains("Invalid amount"));
        let json: serde_json::Value =
            serde_json::from_str(&home.run(&format!("--json {query}"), false)).unwrap();
        assert_eq!(json["error"], error);
    }
    home.run(&format!("1 {} usd", "x".repeat(65)), false);
    assert!(!home.0.join("requests").exists());
    home.run("1 xyz usd", false);
    assert!(home.0.join("requests").exists());
}

#[test]
fn bundled_and_installed_mappings_agree() {
    let home = Home::new("defaults");
    home.seed("currencies.json", FIAT);
    home.seed("rates/coingecko-bitcoin.json", "23");
    for (id, price) in [
        ("ton-tokamak-network", "2"),
        ("toncoin-the-open-network", "7"),
        ("sol-solana", "11"),
    ] {
        home.seed(&format!("rates/coin-{id}.json"), price);
    }
    for installed in [false, true] {
        if installed {
            home.config(include_str!("../config.example.toml"));
        }
        assert!(home.run("1 btc usd", true).contains("23 USD · CoinGecko"));
        home.seed(
            "coins.json",
            r#"[
            {"symbol":"TON","id":"ton-tokamak-network"},
            {"symbol":"GRAM","id":"toncoin-the-open-network"},
            {"symbol":"SOL","id":"sol-other"},{"symbol":"SOL","id":"sol-solana"},
            {"symbol":"BTC","id":"btc-bitcoin"}]"#,
        );
        for (symbol, price) in [("TON", 7.), ("GRAM", 7.), ("SOL", 11.), ("XBT", 23.)] {
            let query = format!("1 {symbol} usd");
            assert!(home.run(&query, true).contains(&format!("≈ {price} USD")));
            let json: serde_json::Value =
                serde_json::from_str(&home.run(&format!("--json {query}"), true)).unwrap();
            assert_eq!(json["result"], price);
        }
        if !installed {
            assert!(!home.0.join(".config/cur/config.toml").exists());
            fs::remove_file(home.cache().join("coins.json")).unwrap();
        }
    }
    home.config("[overrides]\nTON='ton-tokamak-network'");
    assert_eq!(home.run("1 ton usd", true), "1 TON ≈ 2 USD");
}

#[test]
fn shared_symbols_require_a_choice_even_on_cold_start() {
    for (fiat, coins) in [(true, false), (false, true), (true, true)] {
        let home = Home::new("overlap");
        if fiat {
            home.seed(
                "currencies.json",
                r#"[{"symbol":"USD","id":"fiat:USD"},{"symbol":"SYP","id":"fiat:SYP"}]"#,
            );
            home.seed("rates/fiat-SYP.json", "0.2");
        }
        if coins {
            home.seed("coins.json", r#"[{"symbol":"SYP","id":"syp-sypool"}]"#);
            home.seed("rates/coin-syp-sypool.json", "3");
        }
        for query in ["1 syp usd", "1 usd syp"] {
            let error = home.run(query, false);
            assert!(error.contains("Ambiguous symbol SYP"));
            let json: serde_json::Value =
                serde_json::from_str(&home.run(&format!("--json {query}"), false)).unwrap();
            assert_eq!(json["error"], error);
        }
        for (id, available, price) in [("fiat:SYP", fiat, "0.2"), ("syp-sypool", coins, "3")] {
            home.config(&format!("[overrides]\nSYP='{id}'"));
            let line = home.run("1 syp usd", available);
            if available {
                assert!(line.contains(&format!("≈ {price} USD")));
            } else {
                assert!(line.contains(id));
            }
        }
    }
}

#[test]
fn fresh_fallback_skips_network_even_with_expired_primary() {
    let home = Home::new("cache-first");
    home.track_requests();
    home.seed("currencies.json", FIAT);
    home.seed("coins.json", COINS);
    home.seed("rates/coingecko-bitcoin.json", "23");
    fs::write(home.cache().join("rates/coin-btc-bitcoin.json"), "[0,17]").unwrap();
    for amount in [1, 2] {
        assert_eq!(
            home.run(&format!("{amount} btc usd"), true),
            format!("{amount} BTC ≈ {} USD · CoinGecko", amount * 23)
        );
    }
    assert!(!home.0.join("requests").exists());
}

#[test]
fn failed_catalog_refresh_is_not_repeated_by_the_next_process() {
    let home = Home::new("catalog-retry");
    home.track_requests();
    let coins = home.cache().join("coins.json");
    let expired = format!("[0,{COINS}]");
    fs::write(&coins, &expired).unwrap();
    home.seed("currencies.json", FIAT);
    home.seed("rates/coin-btc-bitcoin.json", "100");
    home.seed("rates/fiat-EUR.json", "0.8");
    let requests = || fs::read_to_string(home.0.join("requests")).unwrap();

    assert_eq!(
        home.run("1 btc eur", true),
        "1 BTC ≈ 125 EUR · using stale crypto catalog"
    );
    let json: serde_json::Value =
        serde_json::from_str(&home.run("--json 1 btc eur", true)).unwrap();
    assert_eq!(
        json["warnings"],
        serde_json::json!(["using stale crypto catalog"])
    );
    assert_eq!(json["from_quote"]["stale"], false);
    assert_eq!(json["to_quote"]["stale"], false);
    assert_eq!(requests().lines().count(), 1);
    assert!(requests().contains("coinpaprika.com"));
    assert_eq!(fs::read_to_string(&coins).unwrap(), expired);

    fs::write(home.cache().join("currencies.json"), format!("[0,{FIAT}]")).unwrap();
    assert!(home.run("1 btc eur", true).contains("stale fiat catalog"));
    assert_eq!(requests().lines().count(), 2);
    assert!(requests().contains("frankfurter.dev"));
    home.run("update", false);
    assert_eq!(requests().lines().count(), 4);
    home.config("[cache]\ncatalog_ttl=0");
    home.run("1 btc eur", true);
    assert_eq!(requests().lines().count(), 6);
}

#[test]
fn independent_catalogs() {
    let home = Home::new("partial");
    home.config(include_str!("../config.example.toml"));
    home.run("1 btc eth", false);
    home.seed("coins.json", COINS);
    home.seed("rates/coin-btc-bitcoin.json", "50000");
    home.seed("rates/coin-eth-ethereum.json", "2000");
    assert_eq!(
        home.run("1 xbt eth", true),
        "1 XBT ≈ 25 ETH · fiat catalog unavailable"
    );
    assert!(home.run("1 btc usd", true).contains("50000 USD"));
    assert!(home.run("1 ron ron", false).contains("fiat:RON"));
    home.run("update", false);
    fs::remove_file(home.cache().join("coins.json")).unwrap();
    home.seed("currencies.json", FIAT);
    home.seed("rates/fiat-EUR.json", "0.8");
    assert_eq!(
        home.run("100 usd eur", true),
        "100 USD ≈ 125 EUR · crypto catalog unavailable"
    );
    assert!(home.run("search eur", true).contains("fiat:EUR"));
}

#[test]
fn configurable_lifetimes_and_timeout() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new("settings");
    home.seed("coins.json", COINS);
    home.seed("currencies.json", FIAT);
    home.seed("rates/coin-btc-bitcoin.json", "100");
    home.seed("rates/fiat-EUR.json", "0.8");
    let curl = home.0.join("curl");
    fs::write(
        &curl,
        r#"#!/bin/sh
[ "$4" = 7 ] || exit 1
echo '{"id":"btc-bitcoin","quotes":{"USD":{"price":200}}}'
"#,
    )
    .unwrap();
    fs::set_permissions(curl, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(home.run("1 btc eur", true), "1 BTC ≈ 125 EUR");
    home.config("[cache]\ncrypto_ttl = 0\n[network]\ntimeout = 7");
    assert_eq!(home.run("1 btc eur", true), "1 BTC ≈ 250 EUR");
    home.config("[cache]\ncatalog_ttl = 0");
    assert!(home.run("1 btc eur", true).contains("stale fiat"));
    for bad in [
        "[network]\ntimeout = 0",
        "[cache]\nfiat_ttl = -1",
        "[network]\ntimeout_ms = 1",
    ] {
        home.config(bad);
        assert!(home.run("1 btc usd", false).contains("config.toml"));
    }
}

#[test]
fn cold_start_and_provider_selection() {
    use std::os::unix::fs::PermissionsExt;
    let home = Home::new("providers");
    let curl = home.0.join("curl");
    fs::write(
        &curl,
        r#"#!/bin/sh
for url do :; done
case "$url" in
  *coingecko.com/*ids=bitcoin\&vs_currencies=usd) echo '{"bitcoin":{"usd":50000}}' ;;
  *) exit 1 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(curl, fs::Permissions::from_mode(0o755)).unwrap();
    home.config(include_str!("../config.example.toml"));
    assert!(
        home.run("1 btc usd", true)
            .contains("50000 USD · CoinGecko")
    );
    home.config("[overrides]\nBTC='eth-ethereum'");
    home.run("0 btc usd", false);
    home.seed("coins.json", COINS);
    home.config("[providers]\ncrypto=['coinpaprika']\n[overrides]\nBTC='btc-bitcoin'");
    home.run("1 btc usd", false);
    for bad in [
        "[providers]\ncrypto=[]",
        "[providers]\ncrypto=['frankfurter']",
        "[providers]\nfiat=['coinpaprika']",
        "[providers]\ncrypto=['coingecko','coingecko']",
        "[coingecko]\nbtc-bitcoin='../bad'",
    ] {
        home.config(bad);
        assert!(home.run("1 btc usd", false).contains("config.toml"));
    }
}

#[test]
fn json_is_structured_and_preserves_exit_status() {
    let home = Home::new("json");
    let query =
        |args: &str, ok| serde_json::from_str::<serde_json::Value>(&home.run(args, ok)).unwrap();
    assert_eq!(
        query("--json --version", true)["version"],
        env!("CARGO_PKG_VERSION")
    );
    assert!(query("--json update", false)["error"].is_string());
    home.config(include_str!("../config.example.toml"));
    home.seed("coins.json", COINS);
    home.seed("rates/coingecko-bitcoin.json", "50000.12345");
    let result = query("--json 1 xbt usd", true);
    assert_eq!(result["result"], 50000.12345);
    assert_eq!(result["from_quote"]["provider"], "coingecko");
    assert_eq!(result["from_quote"]["stale"], false);
    assert_eq!(result["warnings"][0], "fiat catalog unavailable");
    assert_eq!(
        query("search xbt --json", true)["alias"]["id"],
        "btc-bitcoin"
    );
    assert_eq!(
        query("--json search btc", true)["matches"][0]["ids"][0],
        "btc-bitcoin"
    );
    assert!(query("--json duplicates", true)["matches"].is_array());
    assert_eq!(query("--json 0 usd btc", true)["result"], 0.);
    assert!(query("--json 1 xyz usd", false)["error"].is_string());
    home.config("[cache]\ncrypto_ttl=0");
    assert_eq!(query("--json 1 btc usd", true)["from_quote"]["stale"], true);
    home.config("bad = [");
    assert!(
        query("--json 1 btc usd", false)["error"]
            .as_str()
            .unwrap()
            .contains("config.toml")
    );
}

const FX: &str = r#"[{"symbol":"USD","id":"fiat:USD"},{"symbol":"EUR","id":"fiat:EUR"},
    {"symbol":"PLN","id":"fiat:PLN"},{"symbol":"RUB","id":"fiat:RUB"},
    {"symbol":"XAU","id":"fiat:XAU"}]"#;

#[test]
fn one_snapshot_serves_both_legs_and_new_pairs_offline() {
    let home = Home::new("snapshot");
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.mock_curl(
        r#"
case "$url" in
  */rates\?base=USD) echo '[
    {"base":"USD","quote":"EUR","date":"2024-02-29","rate":0.8},
    {"base":"USD","quote":"PLN","date":"2024-02-28","rate":4},
    {"base":"USD","quote":"RUB","date":"2024-02-29","rate":80},
    {"base":"USD","quote":"XAU","date":"2024-02-29","rate":0.0005},
    {"base":"USD","quote":"BTC","date":"2024-02-29","rate":1}
  ]' ;;
  */tickers/btc-bitcoin\?quotes=USD) echo '{"id":"btc-bitcoin","quotes":{"USD":{"price":100}}}' ;;
  *) exit 1 ;;
esac"#,
    );
    assert_eq!(home.run("1 eur pln", true), "1 EUR ≈ 5 PLN");
    let requests = || fs::read_to_string(home.0.join("requests")).unwrap();
    assert_eq!(
        requests(),
        "https://api.frankfurter.dev/v2/rates?base=USD\n"
    );
    assert_eq!(home.run("1 btc rub", true), "1 BTC ≈ 8000 RUB");
    let calls = requests();
    assert_eq!(calls.lines().count(), 2);
    assert!(calls.contains("coinpaprika.com/v1/tickers/btc-bitcoin"));
    home.track_requests();
    assert_eq!(home.run("1 xau usd", true), "1 XAU ≈ 2000 USD");
    assert_eq!(home.run("1 usd rub", true), "1 USD ≈ 80 RUB");
    assert_eq!(home.run("1 btc eur", true), "1 BTC ≈ 80 EUR");
    assert_eq!(requests(), calls);
    let snapshot = fs::read_to_string(home.cache().join("rates/frankfurter.json")).unwrap();
    assert!(!snapshot.contains("BTC"));

    home.config("[cache]\nfiat_ttl=0");
    assert!(home.run("1 eur pln", true).contains("cached"));
    assert_eq!(requests().lines().count(), 3);
    fs::remove_file(home.cache().join("currencies.json")).unwrap();
    assert!(home.run("1 eur pln", false).contains("Unknown symbol"));
    assert_eq!(
        requests().lines().last(),
        Some("https://api.frankfurter.dev/v2/currencies")
    );
    assert_eq!(requests().lines().count(), 4);
}

#[test]
fn partial_refresh_keeps_missing_and_older_observations_stale() {
    let home = Home::new("partial-fx");
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    let file = home.cache().join("rates/frankfurter.json");
    fs::write(
        &file,
        r#"{
        "EUR":{"date":"2024-01-03","downloaded":1704326400,"usd_price":1.25},
        "PLN":{"date":"2024-01-03","downloaded":1704326400,"usd_price":0.25},
        "RUB":{"date":"2024-01-03","downloaded":1704326400,"usd_price":0.01}
    }"#,
    )
    .unwrap();
    home.mock_curl(
        r#"echo '[
        {"base":"USD","quote":"EUR","date":"2024-01-02","rate":10},
        {"base":"USD","quote":"PLN","date":"2024-01-04","rate":8}
    ]'"#,
    );
    let json: serde_json::Value =
        serde_json::from_str(&home.run("--json 1 eur pln", true)).unwrap();
    assert_eq!(json["result"], 10.);
    assert_eq!(json["from_quote"]["stale"], true);
    assert_eq!(json["to_quote"]["stale"], false);
    assert_eq!(json["to_quote"]["provider"], "frankfurter");
    let cache: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    for code in ["RUB", "EUR"] {
        assert_eq!(cache[code]["downloaded"], 1704326400);
        assert_eq!(cache[code]["date"], "2024-01-03");
    }
    assert_eq!(cache["PLN"]["usd_price"], 0.125);
    home.track_requests();
    assert!(
        home.run("1 usd rub", true)
            .starts_with("1 USD ≈ 100 RUB · cached")
    );
}

#[test]
fn failed_table_download_can_use_both_legacy_cache_layouts() {
    let home = Home::new("legacy-fx");
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.track_requests();
    fs::write(home.cache().join("rates/fiat-EUR.json"), "[0,1.25]").unwrap();
    fs::write(home.cache().join("PLN.json"), "[0,0.25]").unwrap();
    assert!(
        home.run("1 eur pln", true)
            .starts_with("1 EUR ≈ 5 PLN · cached")
    );
    assert_eq!(
        fs::read_to_string(home.0.join("requests"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}

#[test]
fn one_missing_rate_refreshes_both_sides_and_rejects_bad_updates() {
    let home = Home::new("refresh-fx");
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.seed("rates/fiat-EUR.json", "2");
    home.mock_curl(
        r#"echo '[
        {"base":"USD","quote":"EUR","date":"2024-01-03","rate":0.8},
        {"base":"USD","quote":"PLN","date":"2024-01-03","rate":4}
    ]'"#,
    );
    assert_eq!(home.run("1 eur pln", true), "1 EUR ≈ 5 PLN");
    let file = home.cache().join("rates/frankfurter.json");
    let saved = fs::read(&file).unwrap();
    home.config("[cache]\nfiat_ttl=0");
    home.mock_curl(
        r#"echo '[
        {"base":"USD","quote":"EUR","date":"2024-01-04","rate":0.5},
        {"base":"USD","quote":"PLN","date":"2024-01-04","rate":0}
    ]'"#,
    );
    assert!(
        home.run("1 eur pln", true)
            .starts_with("1 EUR ≈ 5 PLN · cached")
    );
    assert_eq!(fs::read(file).unwrap(), saved);
}
