# cur

Convert fiat currencies and cryptocurrencies from the command line on macOS
and Linux. `cur` uses public rates, caches them locally, and needs no API key.

```sh
cur 0.5 btc eur
cur 500 usdt rub
cur 1 eth btc
cur 100 usd pln
```

Currency codes are case-insensitive. Use a decimal point or comma and omit
thousands separators. For scripts and [launchers](#integrations), you can
also pass the full query as one argument, e.g. `cur '0.5 btc eur'`.

## Install

You need a Rust toolchain with Cargo, a system linker, and `curl` on your
`PATH`. From the project directory, run the shell installer directly.

```sh
./install.sh
```

On macOS, use [`./install.sh --vorssaint`](#vorssaint) to also register a
Command Bar shortcut. The default installer leaves launcher settings alone.

The installer builds `~/.local/bin/cur`, creates the [config](#configuration)
only if missing, refreshes both catalogs, and runs `cur 100 usd btc`.
The last two steps need internet access. Rerun the installer to upgrade.

If you use a task runner, pick any one of these shortcuts to the same script.

```sh
make install
mise run install   # mise also manages Rust
just install
```

If mise asks for trust, review `mise.toml` and run `mise trust` in this directory.
If your shell can't find `cur`, add this line to your shell profile.

```sh
export PATH="$HOME/.local/bin:$PATH"
```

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
with that symbol and copy the desired ID into `[overrides]` in your config.

## Configuration

Edit `~/.config/cur/config.toml` to set your aliases and preferred IDs.
If `XDG_CONFIG_HOME` is an absolute path, the installer and CLI use
`$XDG_CONFIG_HOME/cur/config.toml` instead. The file is optional and
`cur` reads it on every run.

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

## Rates and caching

The converter estimates values using USD cross rates. USDT has its own quote.
Only catalog and rate requests go to the providers. The amount stays on your machine.

On macOS, the cache lives in `~/Library/Caches/cur/`. On Linux, it follows
the [XDG defaults](https://specifications.freedesktop.org/basedir/latest/),
using `~/.cache/cur/` or `$XDG_CACHE_HOME/cur/` for an absolute override.
The catalogs refresh on the first request after 24 hours. Quotes in `rates/`
refresh on demand after five minutes for crypto or six hours for currencies and metals.

If a refresh fails, the converter warns you and uses the last saved catalog
or quote when available. Cache age measures time since download. The provider's
rate may be older.

## Integrations

### Vorssaint

I use `cur` in the [Vorssaint](https://github.com/vorssaint/vorssaint-utils) Command Bar.
Quit Vorssaint before adding the shortcut for the first time. Run one of
these commands from the project directory, then reopen Vorssaint.

```sh
./install.sh --vorssaint
make install-vorssaint
mise run install-vorssaint
just install-vorssaint
```

Type `cur 0.5 btc eur` in the Command Bar and press Return to copy the result.
The Command Bar must be enabled. The installer leaves global hotkeys alone.

The [registration script](integrations/vorssaint/install.swift) uses Swift
from the Xcode Command Line Tools and the shortcut format in
[Vorssaint 3.4.7](https://github.com/vorssaint/vorssaint-utils/blob/v3.4.7/Sources/Vorssaint/Services/CommandBar/CommandBarLinks.swift).
It adds `cur` to `commandBarLinks` once. If another shortcut already uses
that name, registration stops without replacing it.

For manual setup, open **Settings → Command Bar → Your Shortcuts → Add Shortcut → Script**.
Name it `cur`, select `~/.local/bin/cur`, and leave both options unchecked.
After editing the currency config, reopen the Command Bar to clear its
cached result for the same query.

### Raycast

In **Settings → Extensions → + → Add Script Directory**, select the
[`integrations/raycast`](integrations/raycast) directory. Run the
[Script Command](https://github.com/raycast/script-commands) **Convert Currency**
and enter `0.5 btc eur` as its argument.

### Alfred

Create a workflow with a [Keyword](https://www.alfredapp.com/help/workflows/inputs/keyword/)
named `cur` and a required argument. Connect it to a
[Run Script](https://www.alfredapp.com/help/workflows/actions/run-script/)
action using `/bin/bash` **with input as argv**.

```sh
exec "$HOME/.local/bin/cur" "$1"
```

Connect the result to [Copy to Clipboard](https://www.alfredapp.com/help/workflows/outputs/copy-to-clipboard/)
with `{query}` as the text. Try `cur 0.5 btc eur` in Alfred.

## License

You may use this project under either the [MIT License](LICENSE-MIT)
or the [Apache License 2.0](LICENSE-APACHE).
