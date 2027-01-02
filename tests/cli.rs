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
        use chrono::Datelike;
        use std::os::unix::fs::PermissionsExt;
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
        let stamp = chrono::DateTime::from_timestamp(now as i64, 0).unwrap();
        let today = stamp.date_naive();
        let response = response
            .replace("$STAMP", &format!("{stamp:?}"))
            .replace("$TODAY", &today.to_string())
            .replace("$YESTERDAY", &today.pred_opt().unwrap().to_string())
            .replace(
                "$CBR_DATE",
                &format!("{:02}.{:02}.{}", today.day(), today.month(), today.year()),
            );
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
        self.args(&[query], success)
    }

    fn args(&self, args: &[&str], success: bool) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_cur"))
            .env_clear()
            .env("HOME", &self.0)
            .env("PATH", &self.0)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.success(), success, "{args:?}: {output:?}");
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
fn default_target_is_optional_and_respects_aliases_and_explicit_choices() {
    let home = Home::new("default-target");
    home.track_requests();
    home.seed("currencies.json", FIAT);
    home.seed("coins.json", COINS);
    home.seed("rates/coin-btc-bitcoin.json", "100");
    assert!(home.run("1 usd", false).contains("btc eur"));
    home.config("default_target='xbt'\n[aliases]\nXBT='BTC'");
    assert_eq!(home.run("0,2 usd", true), home.run("0,2 usd xbt", true));
    let q: serde_json::Value =
        serde_json::from_str(&home.args(&["--json", "1", "usd"], true)).unwrap();
    assert_eq!(q["to"], "XBT");
    assert_eq!(q["result"], 0.01);
    assert!(home.run("search btc", true).contains("btc-bitcoin"));
    for code in ["TON", "UNKNOWN", "bad target"] {
        home.config(&format!("default_target='{code}'"));
        let error = home.run("1 usd", false);
        assert!(error.contains("default_target"));
        if code == "TON" {
            assert!(error.contains("GRAM"));
        }
        assert_eq!(home.run("1 btc usd", true), "1 BTC ≈ 100 USD");
    }
    assert!(!home.0.join("requests").exists());
}

#[test]
fn offline_never_refreshes_catalogs_or_prices() {
    let home = Home::new("offline");
    home.track_requests();
    assert!(home.run("update --offline", false).contains("--offline"));
    let empty = home.run("--offline --json 1 btc usd", false);
    assert!(empty.contains("coins.json") && empty.contains("currencies.json"));
    assert_eq!(fs::read_dir(home.cache()).unwrap().count(), 1);
    home.seed("coins.json", COINS);
    home.seed("rates/coin-btc-bitcoin.json", "100");
    assert!(
        home.run("--offline 1 btc usd", true)
            .contains("fiat catalog unavailable")
    );
    assert!(home.run("1 ron usd --offline", false).contains("fiat:RON"));
    home.config("");
    assert!(home.run("1 ron usd --offline", false).contains("Ambiguous"));
    assert!(
        home.run("1 btc eur --offline", false)
            .contains("fiat catalog unavailable")
    );
    home.seed("currencies.json", FX);
    home.seed("rates/fiat-EUR.json", "1.25");
    assert_eq!(home.run("--offline 1 btc eur", true), "1 BTC ≈ 80 EUR");
    home.config("[providers]\ncrypto=['coingecko']");
    assert!(
        home.run("--offline 1 btc usd", false)
            .contains("No cached rate")
    );
    home.config("[cache]\ncatalog_ttl=0\nfiat_ttl=0\ncrypto_ttl=0");
    let stale = home.run("1 btc eur --offline", true);
    assert!(stale.contains("cached ") && stale.contains("stale crypto catalog"));
    let q: serde_json::Value =
        serde_json::from_str(&home.run("--offline --json 1 btc eur rub eth", false)).unwrap();
    assert_eq!(q["warnings"].as_array().unwrap().len(), 2);
    assert!(q["warnings"][0].as_str().unwrap().contains("min ago"));
    assert_eq!(q["results"][0]["from_quote"]["stale"], true);
    assert_eq!(q["results"][0]["to_quote"]["stale"], true);
    assert!(q["results"][1]["error"].as_str().unwrap().contains("RUB"));
    assert!(
        q["results"][2]["error"]
            .as_str()
            .unwrap()
            .contains("eth-ethereum")
    );
    assert!(
        home.run("--offline search btc", true)
            .contains("btc-bitcoin")
    );
    home.run("duplicates --offline", true);
    assert_eq!(fs::read_dir(home.cache()).unwrap().count(), 3);
    assert_eq!(fs::read_dir(home.cache().join("rates")).unwrap().count(), 2);
    assert!(!home.0.join("requests").exists());
}

#[test]
fn dollar_tickers_are_distinct_from_usd_and_unprefixed_tokens() {
    let home = Home::new("dollar-token");
    home.track_requests();
    for query in [
        "1 $ usd",
        "1 $$michi usd",
        "1 usd $",
        "1 michi$ usd",
        "1 $€ usd",
    ] {
        home.run(query, false);
    }
    assert!(!home.0.join("requests").exists());
    home.seed("currencies.json", FIAT);
    home.seed(
        "coins.json",
        r#"[{"symbol":"$MICHI","id":"michi-michicoin"},{"symbol":"MICHI","id":"michi-other"}]"#,
    );
    home.seed("rates/coin-michi-michicoin.json", "2");
    home.seed("rates/coin-michi-other.json", "4");
    home.config("default_target='$michi'\n[aliases]\nCAT='$MICHI'");
    assert!(
        home.run("--offline search $michi", true)
            .contains("$MICHI: michi-michicoin")
    );
    assert_eq!(home.run("1 $michi usd", true), "1 $MICHI ≈ 2 USD");
    assert_eq!(
        home.run("4 usd", true),
        home.args(&["4", "usd", "to", "$michi"], true)
    );
    assert_eq!(home.run("4$ $michi", true), "4 USD ≈ 2 $MICHI");
    let q: serde_json::Value =
        serde_json::from_str(&home.run("--json 4 usd $michi michi cat", true)).unwrap();
    assert_eq!(q["results"][0]["to"], "$MICHI");
    assert_eq!(q["results"][0]["result"], 2.);
    assert_eq!(q["results"][1]["result"], 1.);
    assert_eq!(q["results"][2]["result"], 2.);
    assert!(!home.0.join("requests").exists());
}

#[test]
fn currency_suffixes_share_the_ticker_conversion_path() {
    let home = Home::new("suffixes");
    home.track_requests();
    home.config("default_target='EUR'");
    for bad in [
        "$ rub",
        "1€$ rub",
        "1$$ rub",
        "1$ eur rub",
        "1 $ rub",
        "1$ €",
        "1¥ rub",
        "1£ rub",
        "$1 rub",
        "1$ usd ₽",
    ] {
        home.run(bad, false);
    }
    assert!(!home.0.join("requests").exists());
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.seed("rates/fiat-EUR.json", "1.25");
    home.seed("rates/fiat-RUB.json", "0.0125");
    for (short, full) in [
        ("100$ rub", "100 usd rub"),
        ("25,5€ usd", "25,5 eur usd"),
        ("500.5₽ eur", "500.5 rub eur"),
        ("10$", "10 usd eur"),
    ] {
        assert_eq!(home.run(short, true), home.run(full, true));
    }
    let q: serde_json::Value =
        serde_json::from_str(&home.args(&["--json", "1,5€", "usd"], true)).unwrap();
    assert_eq!(q["from"], "EUR");
    assert_eq!(q["result"], 1.875);
    assert!(!home.0.join("requests").exists());
}

#[test]
fn doctor_reports_bad_defaults_and_rejected_rows_without_exposing_data() {
    let home = Home::new("doctor-rows");
    home.track_requests();
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.config("default_target='PRIVATE VALUE'");
    let report =
        |ok| serde_json::from_str::<serde_json::Value>(&home.run("doctor --json", ok)).unwrap();
    let q = report(false);
    assert_eq!(q["ok"], false);
    assert_eq!(q["warnings"][0], home.run("1 usd", false));
    assert!(!q.to_string().contains("PRIVATE"));
    assert!(home.run("doctor", false).contains("default_target"));
    assert_eq!(home.run("0 usd eur", true), "0 USD = 0 EUR");
    home.config("default_target='$MICHI'");
    assert_eq!(report(true)["warnings"], serde_json::json!([]));
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let snapshot = serde_json::json!({
        "EUR":{"date":utc_day(),"downloaded":now,"usd_price":1.25},
        "PLN":{"date":utc_day(),"downloaded":now,"usd_price":-1},
        "RUB":{"date":utc_day(),"downloaded":now+86400,"usd_price":0.01}
    })
    .to_string();
    let file = home.cache().join("rates/frankfurter.json");
    fs::write(&file, &snapshot).unwrap();
    let q = report(false);
    assert_eq!(q["ok"], false);
    assert_eq!(q["quotes"]["fresh"], 1);
    assert_eq!(q["quotes"]["errors"], 2);
    assert!(
        q["warnings"][0]
            .as_str()
            .unwrap()
            .contains("invalid quotes")
    );
    let text = home.run("doctor", false);
    assert!(text.contains("2 errors") && !text.contains("PLN"));
    assert_eq!(home.run("--offline 1 usd eur", true), "1 USD ≈ 0.8 EUR");
    assert_eq!(fs::read_to_string(file).unwrap(), snapshot);
    assert!(!home.0.join("requests").exists());
}

#[test]
fn doctor_is_local_private_and_survives_a_broken_config() {
    let home = Home::new("doctor");
    home.track_requests();
    fs::remove_dir(home.cache().join("rates")).unwrap();
    fs::remove_dir(home.cache()).unwrap();
    let report = |success| {
        serde_json::from_str::<serde_json::Value>(&home.run("--json doctor", success)).unwrap()
    };
    let clean = report(true);
    assert_eq!(clean["config_source"], "bundled");
    assert_eq!(clean["catalogs"]["fiat"]["status"], "missing");
    assert_eq!(clean["version"], env!("CARGO_PKG_VERSION"));
    assert!(clean["binary"].as_str().unwrap().ends_with("/cur"));
    assert!(!home.cache().exists());
    fs::create_dir_all(home.cache().join("rates")).unwrap();
    home.seed("coins.json", COINS);
    home.seed("rates/coin-btc-bitcoin.json", "10");
    home.config("[cache]\ncatalog_ttl=0\n[providers]\nfiat=['frankfurter']");
    let q = report(true);
    assert_eq!(q["catalogs"]["crypto"]["status"], "stale");
    assert_eq!(q["quotes"]["fresh"], 1);
    assert_eq!(q["providers"]["fiat"], serde_json::json!(["frankfurter"]));
    let text = home.run("doctor", true);
    assert!(text.contains("Crypto catalog stale") && text.contains("1 fresh"));
    assert!(!text.contains("btc-bitcoin"));
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let today = chrono::DateTime::from_timestamp(now as i64, 0)
        .unwrap()
        .date_naive();
    let snapshot = serde_json::json!({
        "EUR":{"date":today, "downloaded":now, "usd_price":1.25},
        "PLN":{"date":"2020-01-01", "downloaded":now, "usd_price":0.25}
    });
    fs::write(
        home.cache().join("rates/frankfurter.json"),
        snapshot.to_string(),
    )
    .unwrap();
    let quotes = &report(true)["quotes"];
    assert_eq!(quotes["fresh"], 2);
    assert_eq!(quotes["stale"], 1);
    let xdg = home.0.join("xdg");
    fs::create_dir_all(xdg.join("cur")).unwrap();
    let path = xdg.join("cur/config.toml");
    fs::write(&path, "[network]\ntimeout=7").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cur"))
        .env_clear()
        .env("HOME", &home.0)
        .env("PATH", &home.0)
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let q: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(q["config_path"], path.to_str().unwrap());
    assert_eq!(q["timeout_seconds"], 7);
    home.config("secret = [\"PRIVATE-VALUE\"");
    let broken = report(false);
    assert!(!broken.to_string().contains("PRIVATE-VALUE"));
    assert!(broken["providers"].is_null());
    assert_eq!(broken["quotes"]["unknown"], 3);
    let text = home.run("doctor", false);
    assert!(text.contains("Check config.toml") && !text.contains("PRIVATE-VALUE"));
    home.config("");
    home.seed("currencies.json", "null");
    assert_eq!(report(false)["catalogs"]["fiat"]["status"], "invalid");
    fs::remove_file(home.cache().join("currencies.json")).unwrap();
    fs::create_dir(home.cache().join("currencies.json")).unwrap();
    assert_eq!(report(false)["catalogs"]["fiat"]["status"], "unreadable");
    assert!(!home.0.join("requests").exists());
}

#[test]
fn arithmetic_before_conversion_and_invalid_input_without_network() {
    let home = Home::new("cards");
    home.track_requests();
    home.config("default_target='PLN'");
    for query in [
        "1/0 usd pln",
        "(2+3 pln usd",
        "2-3 usd eur",
        "1 usd + 2 eur",
        "1e-999 usd pln eur",
        "-1e-999 usd eur",
        "1,2e-999 usd pln",
        "100+foo pln usd",
        "2**2 usd pln",
    ] {
        let error: serde_json::Value =
            serde_json::from_str(&home.run(&format!("--json {query}"), false)).unwrap();
        assert!(error["error"].is_string(), "{query}");
    }
    home.seed("currencies.json", FX);
    home.seed(
        "coins.json",
        r#"[{"symbol":"USDT","id":"usdt-tether"},{"symbol":"PLN","id":"pln-token"}]"#,
    );
    home.seed("rates/coin-usdt-tether.json", "1");
    home.seed("rates/fiat-PLN.json", "0.25");
    assert_eq!(
        home.run("--offline (100 + 50) * 2 pln usdt", true),
        "300 PLN ≈ 75 USDT"
    );
    assert_eq!(
        home.args(&["20", "+", "4,5", "usdt"], true),
        "24.5 USDT ≈ 98 PLN"
    );
    assert_eq!(home.run("1+2$ pln", true), "3 USD ≈ 12 PLN");
    let q: serde_json::Value =
        serde_json::from_str(&home.run("--json 100+50*2 pln usd usdt", true)).unwrap();
    assert_eq!(q["results"][0]["amount"], 200.);
    assert_eq!(q["results"][1]["result"], 50.);
    assert!(!home.0.join("requests").exists());
}

#[test]
fn optional_to_is_a_separator_only_in_conversions() {
    let home = Home::new("separator");
    home.track_requests();
    home.config("default_target='PLN'");
    for query in [
        "1 to eur",
        "1 usd to",
        "1 usd to to eur",
        "1 usd eur TO rub",
        "1$ to",
    ] {
        assert!(home.run(query, false).contains("to"), "{query}");
    }
    assert!(home.run("1$ to eur rub", false).contains("one target"));
    assert!(!home.0.join("requests").exists());
    home.seed("currencies.json", FX);
    home.seed(
        "coins.json",
        r#"[{"symbol":"USDT","id":"usdt-tether"},{"symbol":"TO","id":"to-token"}]"#,
    );
    home.seed("rates/fiat-PLN.json", "0.25");
    home.seed("rates/coin-usdt-tether.json", "1");
    assert_eq!(
        home.run("100 + 50 pln TO usdt", true),
        home.run("150 pln usdt", true)
    );
    assert_eq!(home.run("1$ to pln", true), home.run("1$ pln", true));
    let batch: serde_json::Value = serde_json::from_str(&home.args(
        &["--json", "25", "usdt", "to", "pln", "usd", "--offline"],
        true,
    ))
    .unwrap();
    assert_eq!(batch["results"][0]["result"], 100.);
    assert_eq!(batch["results"][1]["result"], 25.);
    assert!(home.run("search to", true).contains("to-token"));
    assert!(!home.0.join("requests").exists());
}

fn utc_day() -> chrono::NaiveDate {
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    chrono::DateTime::from_timestamp(now as i64, 0)
        .unwrap()
        .date_naive()
}

#[test]
fn history_requires_one_completed_day_before_any_lookup() {
    let home = Home::new("invalid-date");
    home.track_requests();
    for query in [
        "1 usd eur --date",
        "1 usd eur --date 2024-2-01",
        "1 usd eur --date 2025-02-29",
        "1 usd eur --date 9999-01-01",
        "--date 2020-01-02 1 usd eur --date 2020-01-03",
        "update --date 2020-01-01",
        "doctor --date 2020-01-01",
        "--date 2020-01-01 search ton",
        &format!("1 usd eur --date {}", utc_day()),
    ] {
        let error: serde_json::Value =
            serde_json::from_str(&home.run(&format!("--json {query}"), false)).unwrap();
        assert!(
            error["error"].as_str().unwrap().contains("--date"),
            "{query}"
        );
        assert!(error.get("results").is_none());
    }
    assert!(!home.0.join("requests").exists());
}

#[test]
fn dated_card_conversions_use_exact_prices_in_both_directions() {
    let home = Home::new("psn-history");
    home.seed("currencies.json", FX);
    home.seed(
        "coins.json",
        r#"[{"symbol":"USDT","id":"usdt-tether"},{"symbol":"PLN","id":"pln-token"}]"#,
    );
    home.seed("rates/fiat-PLN.json", "0.5");
    home.seed("rates/coin-usdt-tether.json", "2");
    home.config("default_target='PLN'\n[providers]\nfiat=['frankfurter']");
    let day = utc_day().pred_opt().unwrap();
    home.mock_curl(r#"case "$url" in
        */rates\?base=USD\&date=$YESTERDAY) echo '[{"base":"USD","quote":"PLN","date":"$YESTERDAY","rate":4},{"base":"USD","quote":"EUR","date":"$YESTERDAY","rate":0.8}]' ;;
        */tickers/usdt-tether/historical\?start=$YESTERDAY\&end=$TODAY\&interval=1d\&limit=1) echo '[{"timestamp":"$YESTERDAYT00:00:00Z","price":1}]' ;;
        *) exit 28 ;;
    esac"#);
    let calls = || fs::read_to_string(home.0.join("requests")).unwrap();
    let q: serde_json::Value = serde_json::from_str(&home.run(
        &format!("--json (100+50)*2 pln to usdt eur usdt --date {day}"),
        true,
    ))
    .unwrap();
    assert_eq!(q["requested_date"], day.to_string());
    let rows = &q["results"];
    assert_eq!(rows[0]["result"], 75.);
    assert_eq!(rows[1]["result"], 60.);
    assert_eq!(rows[0], rows[2]);
    assert_eq!(rows[0]["from_quote"]["effective_date"], day.to_string());
    assert_eq!(
        rows[0]["to_quote"]["observed_at"],
        day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
    );
    assert_eq!(rows[0]["to_quote"]["provider"], "coinpaprika");
    assert_eq!(calls().lines().count(), 2);
    let text = home.args(
        &["--date", &day.to_string(), "20+4,5", "usdt", "--offline"],
        true,
    );
    assert!(
        text.starts_with(&format!("{day} · 24.5 USDT ≈ 98 PLN"))
            && text.contains("CoinPaprika")
            && text.contains("Frankfurter")
            && text.contains(&day.to_string())
    );
    assert_eq!(home.run("--offline 1 usdt pln", true), "1 USDT ≈ 4 PLN");
    home.run(
        &format!("--offline 1 usd pln --date {}", day.pred_opt().unwrap()),
        false,
    );
    home.config("[cache]\ncrypto_ttl=0\nfiat_ttl=0");
    for code in ["pln", "usdt"] {
        assert!(
            home.run(&format!("--offline 1 {code} usd --date {day}"), false)
                .contains("offline history")
        );
    }
    home.config("[providers]\ncrypto=['coingecko']");
    assert!(
        home.run(&format!("1 usdt usd --date {day}"), false)
            .contains("CoinPaprika")
    );
    assert_eq!(calls().lines().count(), 2);
}

#[test]
fn historical_rates_never_substitute_current_or_adjacent_days() {
    let home = Home::new("dated-missing");
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.seed("rates/fiat-EUR.json", "1.25");
    home.seed("rates/coin-btc-bitcoin.json", "50000");
    home.mock_curl(
        r#"case "$url" in
        *date=2020-01-04) echo '[{"base":"USD","quote":"EUR","date":"2020-01-04","rate":0.91},{"base":"USD","quote":"PLN","date":"2020-01-03","rate":4}]' ;;
        */rates*) echo '[{"base":"USD","quote":"EUR","date":"$TODAY","rate":2}]' ;;
        */tickers/btc-bitcoin/*) echo '[{"timestamp":"$TODAYT00:00:00Z","price":11}]' ;;
        *) exit 28 ;;
    esac"#,
    );
    let day = utc_day().pred_opt().unwrap();
    let text = home.run("100 usd eur --date 2020-01-04", true);
    assert!(text.contains("91 EUR") && text.contains("2020-01-04"));
    let missing = home.run("--offline 100 usd pln --date 2020-01-04", false);
    assert!(missing.contains("PLN") && missing.contains("2020-01-04"));
    let q: serde_json::Value = serde_json::from_str(
        &home.run(&format!("--date {day} --json 1 usd eur btc eth usd"), false),
    )
    .unwrap();
    for row in &q["results"].as_array().unwrap()[..3] {
        assert!(row["error"].as_str().unwrap().contains(&day.to_string()));
        assert!(row.get("result").is_none());
    }
    assert_eq!(q["results"][3]["result"], 1.);
    assert!(
        !home
            .cache()
            .join("history/v1")
            .join(day.to_string())
            .exists()
    );
    assert!(
        home.run("1 btc usd --date 2000-01-01", false)
            .contains("outside")
    );
    home.run(&format!("--offline --date {day} 1 btc usd"), false);
    let calls = fs::read_to_string(home.0.join("requests")).unwrap();
    assert_eq!(calls.lines().count(), 4, "{calls}");
}

#[test]
fn unknown_options_never_convert_or_call_providers() {
    let home = Home::new("options");
    home.track_requests();
    for flag in ["--ofline", "--jsno", "--dat", "-x"] {
        let message = home.run(&format!("100 usd eur {flag} 2026-01-01"), false);
        assert!(message.contains(flag) && !message.contains('≈'));
        let q: serde_json::Value =
            serde_json::from_str(&home.args(&["--json", flag, "1", "usd", "eur"], false)).unwrap();
        assert_eq!(q, serde_json::json!({"error":message}));
    }
    assert!(home.run("-1 usd eur", false).contains("Invalid amount"));
    assert!(!home.0.join("requests").exists());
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
    for config in [
        "[providers]\nfiat=['frankfurter']",
        "[cache]\ncrypto_ttl=60",
    ] {
        home.config(config);
        let message = home.run("1 ton usd", false);
        assert!(message.contains("GRAM") && message.contains("ton-tokamak-network"));
        let err: serde_json::Value =
            serde_json::from_str(&home.run("--json 1 ton usd", false)).unwrap();
        assert_eq!(err["error"], message);
        assert!(home.run("search ton", true).contains("ton-tokamak-network"));
    }
    home.config("[aliases]\nTON='GRAM'");
    assert_eq!(home.run("1 ton usd", true), "1 TON ≈ 7 USD");
    home.config("[overrides]\nTON='ton-tokamak-network'");
    assert_eq!(home.run("1 ton usd", true), "1 TON ≈ 2 USD");
    let tokamak: serde_json::Value =
        serde_json::from_str(&home.run("--json 1 ton usd", true)).unwrap();
    assert_eq!(tokamak["result"], 2.);
}

#[test]
fn zlotys_never_switch_to_a_token_with_missing_catalogs() {
    for (fiat, coins) in [(true, true), (true, false), (false, true)] {
        let home = Home::new("pln");
        home.track_requests();
        home.config("default_target='PLN'");
        if fiat {
            home.seed("currencies.json", r#"[{"symbol":"USD","id":"fiat:USD"},{"symbol":"PLN","id":"fiat:PLN"},{"symbol":"MAD","id":"fiat:MAD"},{"symbol":"ERN","id":"fiat:ERN"}]"#);
            home.seed("rates/fiat-PLN.json", "0.25");
        }
        if coins {
            home.seed("coins.json",r#"[{"symbol":"PLN","id":"pln-token"},{"symbol":"MAD","id":"mad-token"},{"symbol":"ERN","id":"ern-token"}]"#);
            home.seed("rates/coin-pln-token.json", "5");
        }
        for code in ["mad", "ern"] {
            assert!(
                home.run(&format!("--offline 1 {code} usd"), false)
                    .contains("Ambiguous")
            );
        }
        let result = home.run("--offline 1 pln usd", fiat);
        assert!(result.contains(if fiat { "0.25 USD" } else { "fiat:PLN" }));
        let batch: serde_json::Value =
            serde_json::from_str(&home.run("--offline --json 1 usd pln mad", false)).unwrap();
        assert_eq!(batch["results"][0]["result"].as_f64(), fiat.then_some(4.));
        assert!(!home.0.join("requests").exists());
        let result = home.run("1 usd", fiat);
        assert!(result.contains(if fiat { "4 PLN" } else { "fiat:PLN" }));
        home.config("[overrides]\nPLN='pln-token'");
        assert!(home.run("--offline 1 pln usd", coins).contains(if coins {
            "5 USD"
        } else {
            "pln-token"
        }));
    }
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
fn crypto_retries_are_scoped_to_failed_requests_with_a_fallback() {
    let home = Home::new("quote-retry");
    home.seed("coins.json", COINS);
    home.seed("currencies.json", FIAT);
    let file = home.cache().join("rates/coin-btc-bitcoin.json");
    fs::write(&file, "[1,20]").unwrap();
    home.track_requests();
    let calls = || {
        fs::read_to_string(home.0.join("requests"))
            .unwrap()
            .lines()
            .count()
    };
    assert!(home.run("1 btc usd", true).contains("cached"));
    assert_eq!(calls(), 2);
    let retry = file.with_extension("retry");
    let stamp = fs::read_to_string(&retry).unwrap();
    let q: serde_json::Value = serde_json::from_str(&home.run("--json 2 btc usd", true)).unwrap();
    assert_eq!(q["result"], 40.);
    assert_eq!(q["from_quote"]["stale"], true);
    assert_eq!(fs::read_to_string(&file).unwrap(), "[1,20]");
    home.run("--offline 3 btc usd", true);
    home.run("doctor", true);
    assert_eq!(fs::read_to_string(&retry).unwrap(), stamp);
    assert_eq!(calls(), 2);
    home.run("1 eth usd", false);
    assert_eq!(calls(), 4);
    assert!(!home.cache().join("rates/coin-eth-ethereum.retry").exists());
    home.config("[cache]\ncrypto_ttl=0");
    home.run("1 btc usd", true);
    assert_eq!(calls(), 6);
    home.config("");
    fs::remove_file(&file).unwrap();
    home.run("1 btc usd", false);
    assert_eq!(calls(), 8);
    fs::write(&file, "[1,20]").unwrap();
    fs::write(home.cache().join("rates/coingecko-bitcoin.retry"), "0").unwrap();
    home.mock_curl(r#"echo '{"bitcoin":{"usd":42}}'"#);
    assert_eq!(home.run("1 btc usd", true), "1 BTC ≈ 42 USD · CoinGecko");
    assert_eq!(calls(), 9);
    assert_eq!(home.run("2 btc usd", true), "2 BTC ≈ 84 USD · CoinGecko");
    assert_eq!(calls(), 9);
}

#[test]
fn invalid_crypto_data_does_not_suppress_another_attempt() {
    let home = Home::new("quote-invalid");
    home.seed("coins.json", COINS);
    home.seed("currencies.json", FIAT);
    home.config("[providers]\ncrypto=['coinpaprika']");
    fs::write(home.cache().join("rates/coin-btc-bitcoin.json"), "[0,11]").unwrap();
    home.mock_curl("echo invalid");
    assert!(home.run("1 btc usd", true).contains("cached"));
    home.mock_curl(r#"echo '{"id":"btc-bitcoin","quotes":{"USD":{"price":15}}}'"#);
    assert_eq!(home.run("1 btc usd", true), "1 BTC ≈ 15 USD");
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
echo "$4" >> "$HOME/limits"
echo '{"id":"btc-bitcoin","quotes":{"USD":{"price":200}}}'
"#,
    )
    .unwrap();
    fs::set_permissions(curl, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(home.run("1 btc eur", true), "1 BTC ≈ 125 EUR");
    home.config("[cache]\ncrypto_ttl = 0\n[network]\ntimeout = 7");
    assert_eq!(home.run("1 btc eur", true), "1 BTC ≈ 250 EUR");
    let limit = || {
        fs::read_to_string(home.0.join("limits"))
            .unwrap()
            .lines()
            .last()
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    let warm = limit();
    assert!(warm > 0. && warm <= 3.5, "{warm}");
    fs::remove_file(home.cache().join("rates/coin-btc-bitcoin.json")).unwrap();
    assert_eq!(home.run("1 btc eur", true), "1 BTC ≈ 250 EUR");
    assert_eq!(limit(), 7.);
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
  *coingecko.com/*ids=bitcoin\&vs_currencies=usd\&include_last_updated_at=true) echo '{"bitcoin":{"usd":50000}}' ;;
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
        "[providers]\ncrypto=['cbr']",
        "[providers]\ncrypto=['ecb']",
        "[providers]\nfiat=[]",
        "[providers]\nfiat=['cbr','frankfurter']",
        "[providers]\nfiat=['frankfurter','ecb','ecb']",
        "[providers]\nfiat=['frankfurter','coingecko']",
        "[providers]\nfiat=['coinpaprika']",
        "[providers]\ncrypto=['coingecko','coingecko']",
        "[coingecko]\nbtc-bitcoin='../bad'",
    ] {
        home.config(bad);
        assert!(home.run("1 btc usd", false).contains("config.toml"));
    }
}

#[test]
fn gecko_conflicts_are_checked_after_overrides_and_before_cache_reads() {
    let home = Home::new("gecko-conflicts");
    home.track_requests();
    home.seed("currencies.json", FIAT);
    home.seed("coins.json", COINS);
    for (mapping, id) in [
        ("eth-ethereum='bitcoin'", "bitcoin"),
        ("btc-bitcoin='shared'\neth-ethereum='shared'", "shared"),
    ] {
        home.config(&format!(
            "[providers]\ncrypto=['coingecko']\n[coingecko]\n{mapping}"
        ));
        let err = home.run("1 btc eth", false);
        for part in ["btc-bitcoin", "eth-ethereum", id, "[coingecko]"] {
            assert!(err.contains(part), "{err}");
        }
        home.seed(&format!("rates/coingecko-{id}.json"), "200");
        let json: serde_json::Value =
            serde_json::from_str(&home.run("--json 1 btc eth", false)).unwrap();
        assert_eq!(json["error"], err);
    }
    home.config("[aliases]\nXBT='BTC'\n[providers]\ncrypto=['coingecko']\n[coingecko]\nbtc-bitcoin='custom'");
    home.seed("rates/coingecko-custom.json", "123");
    assert_eq!(home.run("1 xbt usd", true), "1 XBT ≈ 123 USD · CoinGecko");
    home.config("[providers]\ncrypto=['coinpaprika']\n[coingecko]\neth-ethereum='bitcoin'");
    home.seed("rates/coin-btc-bitcoin.json", "10");
    assert_eq!(home.run("1 btc usd", true), "1 BTC ≈ 10 USD");
    assert!(!home.0.join("requests").exists());
}

#[test]
fn coinpaprika_credit_and_compact_launcher_output() {
    let home = Home::new("credit");
    home.track_requests();
    home.seed("coins.json", COINS);
    home.seed("currencies.json", FIAT);
    home.seed("rates/coin-btc-bitcoin.json", "10");
    let credit = "Powered by CoinPaprika https://coinpaprika.com";
    for command in [
        "--help",
        "doctor",
        "--json doctor",
        "search btc",
        "--json search btc",
    ] {
        assert!(home.run(command, true).contains(credit), "{command}");
    }
    assert_eq!(home.run("1 btc usd", true), "1 BTC ≈ 10 USD");
    let json: serde_json::Value =
        serde_json::from_str(&home.run("--json 1 btc usd", true)).unwrap();
    assert_eq!(json["sources"], serde_json::json!([credit]));
    assert!(!home.run("search EUR", true).contains(credit));
    assert!(!home.0.join("requests").exists());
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
fn multiple_targets_share_prices_and_keep_partial_results_in_order() {
    let home = Home::new("many");
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.config("[aliases]\nXBT='BTC'\n[providers]\ncrypto=['coinpaprika']");
    home.mock_curl(r#"case "$url" in
        */rates\?base=USD) echo '[{"base":"USD","quote":"EUR","date":"$TODAY","rate":0.8},{"base":"USD","quote":"RUB","date":"$TODAY","rate":80}]' ;;
        */tickers/btc-bitcoin\?quotes=USD) echo '{"id":"btc-bitcoin","last_updated":"$STAMP","quotes":{"USD":{"price":100}}}' ;;
        *) exit 28 ;;
    esac"#);
    let batch: serde_json::Value =
        serde_json::from_str(&home.run("--json 1 btc eur rub xbt btc eur xyz eth eth", false))
            .unwrap();
    let rows = batch["results"].as_array().unwrap();
    assert_eq!(rows.len(), 8);
    for (row, to) in rows.iter().zip(["eur", "rub", "xbt", "btc", "eur"]) {
        let single: serde_json::Value =
            serde_json::from_str(&home.run(&format!("--json 1 btc {to}"), true)).unwrap();
        for key in ["from", "to", "amount", "result"] {
            assert_eq!(row[key], single[key]);
        }
        for key in ["from_quote", "to_quote"] {
            assert_eq!(row[key]["provider"], single[key]["provider"]);
            assert_eq!(row[key]["usd_price"], single[key]["usd_price"]);
        }
    }
    assert_eq!(rows[5]["to"], "XYZ");
    assert!(rows[5]["error"].as_str().unwrap().contains("Unknown"));
    assert_eq!(rows[6]["to"], "ETH");
    assert!(rows[6]["error"].is_string());
    assert_eq!(rows[6], rows[7]);
    assert_eq!(
        home.run("1 btc eur xyz", false),
        "1 BTC ≈ 80 EUR | XYZ: Unknown symbol: XYZ"
    );
    assert_eq!(
        home.args(&["1", "btc", "usd", "eur"], true),
        "1 BTC ≈ 100 USD | 1 BTC ≈ 80 EUR"
    );
    let calls = fs::read_to_string(home.0.join("requests")).unwrap();
    assert_eq!(calls.lines().count(), 3, "{calls}");
    assert!(home.run("--help", true).contains("100 usd eur rub pln"));
}

#[test]
fn one_snapshot_serves_both_legs_and_new_pairs_offline() {
    let home = Home::new("snapshot");
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.mock_curl(
        r#"
case "$url" in
  */rates\?base=USD) echo '[
    {"base":"USD","quote":"EUR","date":"$TODAY","rate":0.8},
    {"base":"USD","quote":"PLN","date":"$YESTERDAY","rate":4},
    {"base":"USD","quote":"RUB","date":"$TODAY","rate":80},
    {"base":"USD","quote":"XAU","date":"$TODAY","rate":0.0005},
    {"base":"USD","quote":"BTC","date":"$TODAY","rate":1}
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

    home.config("[cache]\nfiat_ttl=0\n[providers]\nfiat=['frankfurter']");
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
fn late_catalog_response_preserves_the_newer_symbol_list() {
    for (name, other, seed, symbol, old, extra) in [
        (
            "coins",
            "currencies.json",
            FIAT,
            "ETH",
            r#"{"symbol":"BTC","id":"btc-bitcoin"}"#,
            r#"{"symbol":"ETH","id":"eth-ethereum"}"#,
        ),
        (
            "currencies",
            "coins.json",
            COINS,
            "EUR",
            r#"{"type":"currency","iso_code":"USD"}"#,
            r#"{"type":"currency","iso_code":"EUR"}"#,
        ),
    ] {
        let home = Home::new(name);
        home.seed(other, seed);
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_cur"), home.0.join("cur")).unwrap();
        home.mock_curl(&format!(
            r#"if [ "$SECOND" = 1 ]; then
            echo '[{old},{extra}]'
        else
            SECOND=1 cur 'search {symbol}' > "$HOME/second" || exit 1
            echo '[{old}]'
        fi"#
        ));
        let query = format!("search {symbol}");
        let first = home.run(&query, true);
        assert!(first.starts_with(symbol));
        assert_eq!(
            first,
            fs::read_to_string(home.0.join("second")).unwrap().trim()
        );
        home.track_requests();
        assert_eq!(home.run(&query, true), first);
        assert_eq!(
            fs::read_to_string(home.0.join("requests"))
                .unwrap()
                .lines()
                .count(),
            2
        );
    }
}

#[test]
fn fresh_catalog_prices_serve_only_the_requested_ids_in_this_run() {
    let home = Home::new("ticker-reuse");
    home.seed("currencies.json", FIAT);
    home.config("[cache]\ncrypto_ttl=0");
    home.mock_curl(r#"case "$url" in
        */tickers\?quotes=USD) echo '[
          {"symbol":"BTC","id":"btc-bitcoin","last_updated":"$STAMP","quotes":{"USD":{"price":200}}},
          {"symbol":"ETH","id":"eth-ethereum","last_updated":"$STAMP","quotes":{"USD":{"price":20}}},
          {"symbol":"SOL","id":"sol-solana","last_updated":"$STAMP","quotes":{"USD":{"price":10}}}
        ]' ;;
        *) exit 28 ;;
    esac"#);
    let q: serde_json::Value = serde_json::from_str(&home.run("--json 1 btc eth", true)).unwrap();
    assert_eq!(q["result"], 10.);
    assert_eq!(q["from_quote"]["provider"], "coinpaprika");
    assert!(q["to_quote"]["observed_at"].is_number());
    assert_eq!(
        fs::read_to_string(home.0.join("requests"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    assert!(!home.cache().join("rates/coin-sol-solana.json").exists());
    let saved = fs::read_to_string(home.cache().join("coins.json")).unwrap();
    assert!(!saved.contains("ticker") && !saved.contains("price"));
    home.mock_curl(
        r#"echo '{"id":"btc-bitcoin","last_updated":"$STAMP","quotes":{"USD":{"price":250}}}'"#,
    );
    assert_eq!(home.run("1 btc usd", true), "1 BTC ≈ 250 USD");
}

#[test]
fn bulk_prices_respect_provider_order_and_fall_back_to_individual_tickers() {
    let home = Home::new("ticker-sources");
    home.seed("currencies.json", FIAT);
    for (providers, stamp, price, expected) in [
        (
            "'coinpaprika'",
            "2020-01-01T00:00:00Z",
            200,
            "1 BTC ≈ 250 USD",
        ),
        ("'coinpaprika'", "$STAMP", 0, "1 BTC ≈ 250 USD"),
        ("'coinpaprika'", "bad", 200, "1 BTC ≈ 250 USD"),
        ("'coingecko'", "$STAMP", 200, "1 BTC ≈ 300 USD · CoinGecko"),
        (
            "'coingecko','coinpaprika'",
            "$STAMP",
            200,
            "1 BTC ≈ 300 USD · CoinGecko",
        ),
    ] {
        home.config(&format!(
            "[providers]\ncrypto=[{providers}]\n[cache]\ncrypto_ttl=0\ncatalog_ttl=0"
        ));
        home.mock_curl(&format!(r#"case "$url" in
            */currencies) echo '[{{"type":"currency","iso_code":"USD"}}]' ;;
            */tickers\?*) echo '[{{"symbol":"BTC","id":"btc-bitcoin","last_updated":"{stamp}","quotes":{{"USD":{{"price":{price}}}}}}}]' ;;
            */tickers/btc-bitcoin*) echo '{{"id":"btc-bitcoin","quotes":{{"USD":{{"price":250}}}}}}' ;;
            *ids=bitcoin*) echo '{{"bitcoin":{{"usd":300}}}}' ;;
            *) exit 28 ;;
        esac"#));
        assert_eq!(home.run("1 btc usd", true), expected);
    }
}

#[test]
fn stale_crypto_observations_fall_through_and_never_renew_the_cache() {
    let home = Home::new("crypto-time");
    home.seed("currencies.json", FIAT);
    home.seed("coins.json", COINS);
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    let primary = home.cache().join("rates/coin-btc-bitcoin.json");
    let old = format!("[{},190]", now - 310);
    fs::write(&primary, &old).unwrap();
    let quote =
        || serde_json::from_str::<serde_json::Value>(&home.run("--json 1 btc usd", true)).unwrap();
    home.mock_curl(&format!(r#"case "$url" in
        *coinpaprika*) echo '{{"id":"btc-bitcoin","last_updated":"2020-01-01T00:00:00Z","quotes":{{"USD":{{"price":100}}}}}}' ;;
        *include_last_updated_at=true) echo '{{"bitcoin":{{"usd":200,"last_updated_at":{}}}}}' ;;
        esac"#,now-60));
    for _ in 0..2 {
        let result = quote();
        assert_eq!(result["result"], 200.);
        assert_eq!(result["from_quote"]["observed_at"], now - 60);
        assert_eq!(result["from_quote"]["stale"], false);
        assert!(result["from_quote"]["age_seconds"].as_u64().unwrap() < 60);
    }
    assert_eq!(fs::read_to_string(&primary).unwrap(), old);
    assert_eq!(
        fs::read_to_string(home.0.join("requests"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    home.config("[providers]\ncrypto=['coingecko']\n[cache]\ncrypto_ttl=0");
    for stamp in [
        format!("{}", now - 61),
        format!("{}", now + 3600),
        "null".into(),
        "1".into(),
    ] {
        home.mock_curl(&format!(
            r#"echo '{{"bitcoin":{{"usd":100,"last_updated_at":{stamp}}}}}'"#
        ));
        let q = quote();
        assert_eq!(q["from_quote"]["stale"], true);
        assert_eq!(q["result"], 200.);
        assert_eq!(q["from_quote"]["observed_at"], now - 60);
    }
    assert!(home.run("1 btc usd", true).contains("price updated"));
}

#[test]
fn late_coin_response_preserves_concurrent_price() {
    for (provider, file, response) in [
        (
            "coinpaprika",
            "coin-btc-bitcoin",
            r#"{"id":"btc-bitcoin","quotes":{"USD":{"price":PRICE}}}"#,
        ),
        (
            "coingecko",
            "coingecko-bitcoin",
            r#"{"bitcoin":{"usd":PRICE}}"#,
        ),
    ] {
        let home = Home::new(provider);
        home.seed("currencies.json", FIAT);
        home.seed("coins.json", COINS);
        home.config(&format!("[providers]\ncrypto=['{provider}']"));
        std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_cur"), home.0.join("cur")).unwrap();
        home.mock_curl(&format!(
            r#"if [ "$SECOND" = 1 ]; then
            echo '{}'
        else
            SECOND=1 cur '1 btc usd' > "$HOME/second" || exit 1
            /bin/cp "$HOME"/{}/rates/{file}.json "$HOME/winner"
            echo '{}'
        fi"#,
            response.replace("PRICE", "200"),
            home.cache().strip_prefix(&home.0).unwrap().display(),
            response.replace("PRICE", "100")
        ));
        assert_eq!(
            home.run("1 btc usd", true),
            fs::read_to_string(home.0.join("second")).unwrap().trim()
        );
        assert_eq!(
            fs::read(home.cache().join(format!("rates/{file}.json"))).unwrap(),
            fs::read(home.0.join("winner")).unwrap()
        );
        home.track_requests();
        assert!(home.run("1 btc usd", true).starts_with("1 BTC ≈ 200 USD"));
        assert_eq!(
            fs::read_to_string(home.0.join("requests"))
                .unwrap()
                .lines()
                .count(),
            2
        );
    }
}

#[test]
fn late_fiat_response_preserves_concurrent_quotes() {
    let home = Home::new("concurrent-fx");
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.config("[providers]\nfiat=['frankfurter']");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_cur"), home.0.join("cur")).unwrap();
    // Finish a second refresh while the first process is still waiting for curl.
    home.mock_curl(
        r#"if [ "$SECOND" = 1 ]; then
            echo '[
                {"base":"USD","quote":"RUB","date":"$TODAY","rate":80},
                {"base":"USD","quote":"PLN","date":"$TODAY","rate":4}
            ]'
        else
            SECOND=1 cur '1 usd rub' > "$HOME/second" || exit 1
            echo '[{"base":"USD","quote":"RUB","date":"$YESTERDAY","rate":75}]'
        fi"#,
    );
    let first = home.run("1 usd rub", true);
    assert_eq!(
        fs::read_to_string(home.0.join("second")).unwrap().trim(),
        "1 USD ≈ 80 RUB"
    );
    home.track_requests();
    assert_eq!(home.run("1 usd rub", true), "1 USD ≈ 80 RUB");
    assert_eq!(home.run("1 usd pln", true), "1 USD ≈ 4 PLN");
    assert_eq!(first, "1 USD ≈ 80 RUB");
    assert_eq!(
        fs::read_to_string(home.0.join("requests"))
            .unwrap()
            .lines()
            .count(),
        2
    );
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
        {"base":"USD","quote":"PLN","date":"$TODAY","rate":8}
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
    home.config("[providers]\nfiat=['frankfurter']");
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
        {"base":"USD","quote":"EUR","date":"$YESTERDAY","rate":0.8},
        {"base":"USD","quote":"PLN","date":"$YESTERDAY","rate":4}
    ]'"#,
    );
    assert_eq!(home.run("1 eur pln", true), "1 EUR ≈ 5 PLN");
    let file = home.cache().join("rates/frankfurter.json");
    let saved = fs::read(&file).unwrap();
    home.config("[cache]\nfiat_ttl=0\n[providers]\nfiat=['frankfurter']");
    home.mock_curl(
        r#"echo '[
        {"base":"USD","quote":"EUR","date":"$TODAY","rate":0.5},
        {"base":"USD","quote":"PLN","date":"$TODAY","rate":0}
    ]'"#,
    );
    assert!(
        home.run("1 eur pln", true)
            .starts_with("1 EUR ≈ 5 PLN · cached")
    );
    assert_eq!(fs::read(file).unwrap(), saved);
}

const BANKS: &str = r#"
echo "$4" >> "$HOME/timeouts"
case "$url" in
  */tickers/btc-bitcoin\?quotes=USD) echo '{"id":"btc-bitcoin","quotes":{"USD":{"price":100}}}' ;;
  https://www.cbr.ru/scripts/XML_daily_eng.asp\?date_req=*) echo '<ValCurs Date="$CBR_DATE">
    <Valute><CharCode>USD</CharCode><Nominal>1</Nominal><Value>80,00</Value></Valute>
    <Valute><CharCode>EUR</CharCode><Nominal>1</Nominal><Value>100,00</Value></Valute>
    <Valute><CharCode>PLN</CharCode><Nominal>10</Nominal><Value>200,00</Value></Valute>
    </ValCurs>' ;;
  https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml) echo '<Cube xmlns="http://www.ecb.int/vocabulary/2002-08-01/eurofxref">
    <Cube time="$TODAY"><Cube currency="USD" rate="1.25"/><Cube currency="PLN" rate="4"/></Cube></Cube>' ;;
  *) exit 28 ;;
esac"#;

fn bank_home(name: &str, order: &str) -> Home {
    let home = Home::new(name);
    home.seed("currencies.json", FX);
    home.seed("coins.json", COINS);
    home.config(&format!("[providers]\nfiat=['frankfurter',{order}]"));
    home.mock_curl(BANKS);
    home
}

#[test]
fn cbr_normalizes_nominals_and_reuses_one_table_for_mixed_pairs() {
    let home = bank_home("cbr", "'cbr','ecb'");
    let json: serde_json::Value =
        serde_json::from_str(&home.run("--json 1 eur pln", true)).unwrap();
    assert_eq!(json["result"], 5.);
    assert_eq!(json["from_quote"]["provider"], "cbr");
    assert_eq!(json["to_quote"]["provider"], "cbr");
    assert_eq!(
        json["sources"],
        serde_json::json!(["via https://www.cbr.ru/"])
    );
    assert_eq!(
        home.run("1 btc rub", true),
        "1 BTC ≈ 8000 RUB · via https://www.cbr.ru/"
    );
    let calls = fs::read_to_string(home.0.join("requests")).unwrap();
    let urls: Vec<_> = calls.lines().collect();
    assert_eq!(urls.len(), 3);
    assert!(urls[0].contains("frankfurter.dev"));
    assert!(urls[1].contains("cbr.ru"));
    assert!(urls[2].contains("coinpaprika.com"));
    let timeouts: Vec<f64> = fs::read_to_string(home.0.join("timeouts"))
        .unwrap()
        .lines()
        .map(|s| s.parse().unwrap())
        .collect();
    assert!(timeouts[0] > 0. && timeouts[0] <= 1.);
    assert!(timeouts[1] > 0. && timeouts[1] <= 1.);
    home.config("[providers]\nfiat=['frankfurter']");
    home.run("1 rub usd", false);
}

#[test]
fn refreshed_fiat_quotes_follow_the_same_order_as_cached_quotes() {
    for (order, pln_source, result) in [("'cbr','ecb'", "cbr", 5.), ("'ecb','cbr'", "ecb", 4.)] {
        let home = bank_home("fiat-priority", "'ecb'");
        // Only PLN is cached for this pair. Fetching RUB also returns a CBR quote for PLN.
        home.run("1 usd pln", true);
        home.config(&format!("[providers]\nfiat=['frankfurter',{order}]"));
        let requests = home.0.join("requests");
        fs::write(&requests, "").unwrap();
        for _ in 0..2 {
            let json: serde_json::Value =
                serde_json::from_str(&home.run("--json 100 rub pln", true)).unwrap();
            assert_eq!(json["result"], result, "{order}");
            assert_eq!(json["from_quote"]["provider"], "cbr");
            assert_eq!(json["to_quote"]["provider"], pln_source);
            assert_eq!(fs::read_to_string(&requests).unwrap().lines().count(), 2);
        }
    }
}

#[test]
fn ecb_is_ordered_and_skips_unsupported_assets() {
    let home = bank_home("ecb", "'ecb','cbr'");
    assert_eq!(
        home.run("1 eur pln", true),
        "1 EUR ≈ 4 PLN · derived from ECB"
    );
    let json: serde_json::Value =
        serde_json::from_str(&home.run("--json 1 usd pln", true)).unwrap();
    assert_eq!(json["to_quote"]["provider"], "ecb");
    assert_eq!(json["result"], 3.2);
    assert_eq!(
        home.run("1 usd rub", true),
        "1 USD ≈ 80 RUB · via https://www.cbr.ru/"
    );
    home.run("1 usd xau", false);
    let requests = fs::read_to_string(home.0.join("requests")).unwrap();
    let hosts: Vec<_> = requests
        .lines()
        .map(|s| s.split('/').nth(2).unwrap())
        .collect();
    assert_eq!(
        hosts,
        [
            "api.frankfurter.dev",
            "www.ecb.europa.eu",
            "api.frankfurter.dev",
            "www.cbr.ru",
            "api.frankfurter.dev"
        ]
    );
}

#[test]
fn failed_and_expired_tables_fall_through_then_use_the_newest_cache() {
    let home = bank_home("expired-bank", "'cbr','ecb'");
    home.mock_curl(&BANKS.replace("$CBR_DATE", "01.01.2000"));
    assert!(home.run("1 eur pln", true).ends_with("derived from ECB"));
    assert!(!home.cache().join("rates/cbr.json").exists());
    let calls = || fs::read_to_string(home.0.join("requests")).unwrap();
    assert_eq!(calls().lines().count(), 3);
    home.config("[providers]\nfiat=['frankfurter','cbr','ecb']\n[cache]\nfiat_ttl=0");
    home.track_requests();
    fs::write(home.cache().join("rates/fiat-EUR.json"), "[0,2]").unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&home.run("--json 1 eur usd", true)).unwrap();
    assert_eq!(json["from_quote"]["provider"], "ecb");
    assert_eq!(json["from_quote"]["stale"], true);
    assert_eq!(calls().lines().count(), 6);
}

#[test]
fn partial_primary_keeps_its_leg_and_missing_catalog_stops_before_quotes() {
    let home = bank_home("partial-primary", "'cbr','ecb'");
    home.mock_curl(&BANKS.replace(
        "case \"$url\" in",
        r#"case "$url" in
  */rates\?base=USD) echo '[{"base":"USD","quote":"EUR","date":"$TODAY","rate":0.5}]' ;;"#,
    ));
    let json: serde_json::Value =
        serde_json::from_str(&home.run("--json 1 eur pln", true)).unwrap();
    assert_eq!(json["result"], 8.);
    assert_eq!(json["from_quote"]["provider"], "frankfurter");
    assert_eq!(json["to_quote"]["provider"], "cbr");
    fs::remove_file(home.cache().join("currencies.json")).unwrap();
    assert!(home.run("1 usd rub", false).contains("Unknown symbol"));
    let calls = fs::read_to_string(home.0.join("requests")).unwrap();
    assert_eq!(calls.lines().count(), 3);
    assert!(calls.trim().ends_with("/currencies"));
}
