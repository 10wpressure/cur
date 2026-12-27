pub mod coingecko;
pub mod coinpaprika;
pub mod frankfurter;

use crate::io::download;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    CoinPaprika,
    CoinGecko,
    Frankfurter,
}

impl Provider {
    pub fn fetch(self, id: &str, timeout: u32) -> Option<f64> {
        let get = |url: &str| download(url, timeout);
        match self {
            Self::CoinPaprika => coinpaprika::price(id, &get(&coinpaprika::url(id))?),
            Self::CoinGecko => coingecko::price(id, &get(&coingecko::url(id))?),
            Self::Frankfurter => frankfurter::price(id, &get(&frankfurter::url(id))?),
        }
    }
}

// Provider IDs are used in both URLs and cache filenames.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 200 && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
}
