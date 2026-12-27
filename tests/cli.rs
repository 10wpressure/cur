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
