# cur for Vorssaint

Type `cur 0.5 btc eur`, `cur 500 usdt rub`, or `cur 1 eth btc` in the Command Bar.
Press Return to copy the result. Currency codes are case-insensitive. Use a
decimal point or comma and omit thousands separators.

## Install on macOS

From the project directory, run either command with the macOS Command Line Tools installed.

```sh
make install       # Use your installed Rust toolchain.
mise run install   # Let mise manage Rust and run the same Make target.
```

If mise asks for trust, review `mise.toml` and run `mise trust` in this directory.
Both commands install or replace `~/.local/bin/cur`, create
`~/.config/vorssaint-cur/config.toml` only if missing, refresh the catalogs,
and run `cur 100 usd btc`. The last two steps need internet access.

In Vorssaint settings, open **Command Bar → Your Shortcuts → Add Shortcut → Script**.
Name the shortcut `cur`, select `~/.local/bin/cur`, and leave both options unchecked.
To upgrade, rerun either install command. The shortcut and your configuration stay in place.

## Find currencies and resolve conflicts

```sh
cur search sol    # Search by symbol or ID, with exact matches first.
cur duplicates    # List shared symbols, including those with overrides.
cur update        # Refresh both catalogs immediately.
```

[CoinPaprika](https://docs.coinpaprika.com/api-reference/tickers/get-tickers-for-all-active-coins)
supplies the coins available through its public API.
[Frankfurter](https://frankfurter.dev/) supplies currencies and metals.
Listings change over time. If several assets share a symbol, run `cur search`
with that symbol and copy the desired ID into the `[overrides]` section of
`~/.config/vorssaint-cur/config.toml`.

```toml
[aliases]
XBT = "BTC"

[overrides]
SOL = "sol-solana"
RON = "fiat:RON"
```

Use uppercase keys. The converter follows aliases first, then checks for an
explicit ID. Without an override, the symbol must have exactly one match.
For example, set `RON = "ron-ronin-token"` to select Ronin instead of the
Romanian leu. A missing or mismatched ID produces an error.

The [example configuration](config.example.toml) maps `TON` to `GRAM`
(formerly Toncoin). CoinPaprika uses `TON` for Tokamak Network.

The configuration file is optional. The converter reads it on every run
and never writes to it. After editing it, reopen the Command Bar to clear
Vorssaint's cached result for the same query.

## Rates and caching

The converter estimates values using USD cross rates. USDT has its own quote.
Only catalog and rate requests go to the providers. The amount stays on your Mac.

The first run requires a network connection. The converter stores `currencies.json`
and `coins.json` in `~/Library/Caches/vorssaint-cur/` and refreshes each on the
first request after 24 hours. Quotes in `rates/` refresh on demand after five
minutes for crypto or six hours for currencies and metals.

If a refresh fails, the converter warns you and uses the last saved catalog
or quote when available. Cache age measures time since download. The provider's
rate may be older.

## License

You may use this project under either the [MIT License](LICENSE-MIT)
or the [Apache License 2.0](LICENSE-APACHE).
