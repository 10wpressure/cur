use serde_json::Value;

pub const CATALOG: &str = "https://api.coinpaprika.com/v1/tickers?quotes=USD";

pub fn url(id: &str) -> String {
    format!("https://api.coinpaprika.com/v1/tickers/{id}?quotes=USD")
}

pub fn price(id: &str, data: &Value) -> Option<f64> {
    if data["id"] != id {
        return None;
    }
    data["quotes"]["USD"]["price"].as_f64()
}
