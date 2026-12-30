use serde_json::Value;
use std::{collections::BTreeMap, sync::LazyLock};

// Exact CoinPaprika IDs only. Symbols can identify several unrelated tokens.
static IDS: LazyLock<BTreeMap<String, (String, String)>> = LazyLock::new(|| {
    toml::from_str(include_str!("coingecko.toml")).expect("valid built-in CoinGecko mappings")
});

pub fn mapped_id<'a>(id: &str, custom: &'a BTreeMap<String, String>) -> Option<&'a str> {
    custom
        .get(id)
        .or_else(|| IDS.get(id).map(|(_, value)| value))
        .map(String::as_str)
}

pub fn validate_mappings(custom: &BTreeMap<String, String>) -> Result<(), String> {
    let built_in = IDS
        .iter()
        .filter(|(id, _)| !custom.contains_key(*id))
        .map(|(id, (_, gecko))| (id, gecko));
    let mut owners = BTreeMap::new();
    for (id, gecko) in built_in.chain(custom) {
        if let Some(other) = owners.insert(gecko, id) {
            return Err(format!(
                "config.toml: {other} and {id} both map to {gecko}. Set distinct IDs in [coingecko] or remove the conflicting override"
            ));
        }
    }
    Ok(())
}

pub fn known_pair(symbol: &str, id: &str) -> bool {
    IDS.get(id).is_some_and(|(code, _)| code == symbol)
}

pub fn url(id: &str) -> String {
    format!(
        "https://api.coingecko.com/api/v3/simple/price?ids={id}&vs_currencies=usd&include_last_updated_at=true"
    )
}

pub fn price(id: &str, data: &Value) -> Option<(f64, Option<u64>)> {
    let row = data.get(id)?;
    let observed = match row.get("last_updated_at") {
        None => None,
        Some(value) => Some(value.as_u64()?),
    };
    Some((row["usd"].as_f64()?, observed))
}

#[test]
fn checked_ids() {
    validate_mappings(&BTreeMap::new()).unwrap();
    assert!(
        IDS.iter()
            .all(|(id, (_, gecko))| super::valid_id(id) && super::valid_id(gecko))
    );
    assert_eq!(mapped_id("btc-bitcoin", &BTreeMap::new()), Some("bitcoin"));
    assert_eq!(mapped_id("btc-bobby-the-cat", &BTreeMap::new()), None);
}
