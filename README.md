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

Homebrew, mise and the release archives install prebuilt binaries for
Apple Silicon Macs and x86-64 Linux. Keep `curl` on your `PATH`.
For automatic Vorssaint or Raycast setup, use the [archive installer](#release-archives).

### Homebrew

```sh
brew install 10wpressure/tap/cur
cur --version
```

### mise

```sh
mise use -g 'github:10wpressure/cur[filter_bins=cur]@0.1.1'
cur --version
```

Use `@latest` instead of `@0.1.1` to follow the latest eligible release.
The filter keeps `install.sh` off your `PATH` with older archives.

### Release archives

Download the archive for your machine from [GitHub Releases](https://github.com/10wpressure/cur/releases).

| Platform | Archive |
| --- | --- |
| macOS on Apple Silicon | `cur-aarch64-apple-darwin.tar.gz` |
| Linux x86-64 (glibc, built on Ubuntu 24.04) | `cur-x86_64-unknown-linux-gnu.tar.gz` |

Compare the archive's `shasum -a 256` or `sha256sum` output with the entry
in the release's `SHA256SUMS`. Extract the archive and open the extracted
folder in Terminal. The macOS binaries are not notarized by Apple.

```sh
./install.sh                     # CLI only
./install.sh --no-integrations   # Explicit CLI-only install
./install.sh --all               # CLI, Vorssaint and Raycast on macOS
```

On macOS, `--all` combines [`--vorssaint`](#vorssaint) and [`--raycast`](#raycast).
You can also use either flag on its own. Quit Vorssaint before registering
the shortcut for the first time. Raycast may need you to add the script
directory once.

`--no-integrations` leaves existing shortcuts untouched. Use it on its own.

The installer puts `cur` in `~/.local/bin` and creates the [config](#configuration)
only if missing. To upgrade, run the installer from the new archive.
Try `~/.local/bin/cur 100 usd btc` with internet access to fetch rates.
If your shell can't find `cur`, add this line to your shell profile.

```sh
export PATH="$HOME/.local/bin:$PATH"
```

### Install with Cargo

Install the [`cur-cli` crate](https://crates.io/crates/cur-cli) for the CLI alone.
The executable is named `cur`. Keep `curl` on your `PATH`.

```sh
cargo install cur-cli --locked
cur --version
```

Cargo leaves launcher settings and configuration files untouched. Use the
archive or the source installer for automatic launcher setup.

### Build from source

With Rust, Cargo, a system linker and `curl`, run the same `./install.sh`
commands from the project directory. The source installer also refreshes
both catalogs and runs `cur 100 usd btc` over the network.

If you use a task runner, pick any one of these shortcuts to the same script.

```sh
make install
mise run install   # mise also manages Rust
just install
```

Use `install-all` in place of `install` for both launcher integrations.

If mise asks for trust, review `mise.toml` and run `mise trust` in this directory.

## Find currencies and resolve conflicts

```sh
cur --help        # Show usage and examples.
cur --version     # Print the installed version.
cur search sol    # Search by symbol or ID, with exact matches first.
cur duplicates    # List shared symbols, including those with overrides.
cur update        # Refresh both catalogs immediately.
```

[CoinPaprika](https://docs.coinpaprika.com/api-reference/tickers/get-tickers-for-all-active-coins)
supplies the coins available through its public API.
[Frankfurter](https://frankfurter.dev/) supplies currencies and metals.
Listings change over time. If several assets share a symbol, run `cur search`
with that symbol and copy the desired ID into `[overrides]` in your config.

## JSON output

Add `--json` before or after a query for one JSON object on stdout.
Errors return a nonzero exit status and an `error` string. Cache write
diagnostics go to stderr.

```sh
cur --json 0.5 btc eur
cur 100 usd btc --json | jq '.result'
cur --json search sol
cur --json duplicates
cur --json update
```

Conversions include the numeric `amount`, `from`, `to`, and `result`
before display rounding. Each of `from_quote` and `to_quote` contains
`provider`, `usd_price`, `age_seconds`, and `stale`. USD uses a fixed price
of 1 and a null provider. Zero amounts and conversions to the same asset
need no quotes, so both quote fields are null.

Search and duplicate queries return `matches` with symbols, IDs and overrides.
An alias lookup also returns `alias` with its target and resolved ID or error.
Updates return the number of distinct `symbols`. Check `warnings` on all four
commands for incomplete or stale catalogs.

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

### Quote providers

```toml
[providers]
crypto = ["coinpaprika", "coingecko"]
fiat = ["frankfurter"]

[coingecko]
btc-bitcoin = "bitcoin"
```

For each asset, `cur` checks the first provider's cache and tries that API
if needed. It then tries the next provider on a failed or invalid response.
If all fail, it uses the most recent cached quote among the configured
providers and reports its age. Each provider has its own cache.
Set `crypto = ["coinpaprika"]` to turn off fallback, or reverse the order
to prefer [CoinGecko](https://docs.coingecko.com/reference/simple-price).
Keyless requests are [rate limited](https://docs.coingecko.com/docs/errors-and-rate-limits).

Catalogs still come from CoinPaprika and Frankfurter. A CoinGecko quote
requires an exact [ID mapping](src/providers/coingecko.toml). The optional
`[coingecko]` table adds or replaces mappings by CoinPaprika ID. Check
the [CoinGecko ID](https://docs.coingecko.com/demo/reference/coins-list)
carefully, since unrelated coins can share a symbol. Unmapped assets skip
CoinGecko. With no coin catalog at all, supported built-in symbol/ID pairs
explicitly pinned in `[overrides]` can still be used when CoinGecko is enabled.

### Cache

On macOS, the cache lives in `~/Library/Caches/cur/`. On Linux, it follows
the [XDG defaults](https://specifications.freedesktop.org/basedir/latest/),
using `~/.cache/cur/` or `$XDG_CACHE_HOME/cur/` for an absolute override.
The catalogs refresh on the first request after 24 hours. Quotes in `rates/`
refresh on demand after five minutes for crypto or six hours for currencies and metals.

Set `crypto_ttl`, `fiat_ttl`, and `catalog_ttl` under `[cache]` in
`config.toml` to change those intervals. All values are in seconds. Set a TTL
to zero to try a refresh every time while keeping the last value for outages.
Under `[network]`, `timeout` limits each HTTP request (default 2 seconds,
positive integers only). See the [example](config.example.toml) for defaults.

If a refresh fails, the converter warns you and uses the last saved catalog
or quote when available. Cache age measures time since download. The provider's
rate may be older.

If one catalog is unavailable and has no usable cache, `cur` uses the
remaining catalog and flags the missing one. USD remains available as the
base currency. Search results and duplicate detection then cover only the
available data. A configured override must still match. `cur update` fails
unless both catalogs refresh.

## Integrations

### Vorssaint

I use `cur` in the [Vorssaint](https://github.com/vorssaint/vorssaint-utils) Command Bar.
Quit Vorssaint before adding the shortcut for the first time. Run
`./install.sh --vorssaint` from the extracted archive or use any of
these commands from the source directory, then reopen Vorssaint.

```sh
./install.sh --vorssaint
make install-vorssaint
mise run install-vorssaint
just install-vorssaint
```

Type `cur 0.5 btc eur` in the Command Bar and press Return to copy the result.
The Command Bar must be enabled. The installer leaves global hotkeys alone.

The macOS archive includes a prebuilt registration helper. Building the
[helper](integrations/vorssaint/install.swift) from source requires Swift
from the Xcode Command Line Tools. It uses the shortcut format in
[Vorssaint 3.4.7](https://github.com/vorssaint/vorssaint-utils/blob/v3.4.7/Sources/Vorssaint/Services/CommandBar/CommandBarLinks.swift).
It adds `cur` to `commandBarLinks` once. If another shortcut already uses
that name, registration stops without replacing it.

For manual setup, open **Settings → Command Bar → Your Shortcuts → Add Shortcut → Script**.
Name it `cur`, select `~/.local/bin/cur`, and leave both options unchecked.
After editing the currency config, reopen the Command Bar to clear its
cached result for the same query.

### Raycast

Run `./install.sh --raycast` on macOS to copy the
[Script Command](integrations/raycast/cur.sh) to `~/.config/raycast/scripts/cur.sh`.
An absolute `XDG_CONFIG_HOME` replaces `~/.config`. The equivalent task
is `install-raycast` in Make, mise, and just.

If you already have a folder registered with Raycast, use it directly.

```sh
RAYCAST_SCRIPT_DIR="$HOME/My Scripts" ./install.sh --raycast
```

For a new folder, open [Raycast Settings](https://manual.raycast.com/script-commands),
choose **Add Script Directory** under **Script Commands**, and select the folder
printed by the installer once. Run **Convert Currency** and enter `0.5 btc eur`.
The installer leaves an existing, different `cur.sh` untouched.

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
