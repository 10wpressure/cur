pub mod coingecko;
pub mod coinpaprika;
pub mod fiat;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    CoinPaprika,
    CoinGecko,
    Frankfurter,
    Cbr,
    Ecb,
}

// Provider IDs are used in both URLs and cache filenames.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}
