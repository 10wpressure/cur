use serde_json::Value;

pub const CREDIT: &str = "Powered by CoinPaprika https://coinpaprika.com";
pub const CATALOG: &str = "https://api.coinpaprika.com/v1/tickers?quotes=USD";

pub fn url(id: &str) -> String {
    format!("https://api.coinpaprika.com/v1/tickers/{id}?quotes=USD")
}

pub fn price(id: &str, data: &Value) -> Option<(f64, Option<u64>)> {
    if data["id"] != id {
        return None;
    }
    let observed = match data.get("last_updated") {
        None => None,
        Some(value) => Some(
            chrono::DateTime::parse_from_rfc3339(value.as_str()?)
                .ok()?
                .timestamp()
                .try_into()
                .ok()?,
        ),
    };
    Some((data["quotes"]["USD"]["price"].as_f64()?, observed))
}
