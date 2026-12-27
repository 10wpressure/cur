use serde_json::Value;

pub const CATALOG: &str = "https://api.frankfurter.dev/v2/currencies";

pub fn url(code: &str) -> String {
    format!("https://api.frankfurter.dev/v2/rate/USD/{code}")
}

pub fn price(code: &str, data: &Value) -> Option<f64> {
    if data["base"] != "USD" || data["quote"] != code {
        return None;
    }
    Some(1. / data["rate"].as_f64()?)
}
