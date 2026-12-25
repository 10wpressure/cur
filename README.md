# cur for Vorssaint

Type `cur 0.5 btc eur`, `cur 500 usdt rub`, or `cur 1 eth btc` in the Command Bar.
Press Return to copy the result. Currency codes are case-insensitive. Use a
decimal point or comma and omit thousands separators.

## Install on macOS

Install Rust, then run these commands from the project directory.

```sh
cargo install --locked --path . --root "$HOME/.local"
"$HOME/.local/bin/cur" '100 usd btc'
```

In Vorssaint settings, open **Command Bar → Your Shortcuts → Add Shortcut → Script**.
Name the shortcut `cur`, select `~/.local/bin/cur`, and leave both options unchecked.
To upgrade, replace the executable at the same path.

## Rates and caching

The converter estimates values using USD cross rates. It sends currency codes
to [CoinPaprika](https://docs.coinpaprika.com/) and [Frankfurter](https://frankfurter.dev/).
The amount stays on your Mac. USDT has its own quote.

The `COINS` and `FIAT` lists in [src/main.rs](src/main.rs) define the supported
assets. Each coin has an explicit CoinPaprika ID. Before adding a coin,
check that its symbol is unique across both lists.

The converter caches quotes in `~/Library/Caches/vorssaint-cur/` and refreshes
them on demand after five minutes for crypto or six hours for fiat currencies.
If a refresh fails, it shows the age of the last saved quote or reports an
error if no quote is available. Cache age measures time since download.
The provider's rate may be older.
