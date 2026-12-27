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
