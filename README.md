# cur

[![Release](https://img.shields.io/github/v/release/10wpressure/cur)](https://github.com/10wpressure/cur/releases/latest)
[![crates.io](https://img.shields.io/crates/v/cur-cli)](https://crates.io/crates/cur-cli)
[![Homebrew](https://img.shields.io/badge/Homebrew-cur-FBB040?logo=homebrew&logoColor=white)](https://github.com/10wpressure/homebrew-tap#cur)
[![License](https://img.shields.io/crates/l/cur-cli)](https://github.com/10wpressure/cur#license)

Convert currencies, cryptocurrencies and metals from the terminal on macOS
and Linux. No API key required. Rates are approximate and cached locally.
The amount you enter stays on your machine.

Crypto catalog and prices · [Powered by CoinPaprika](https://coinpaprika.com).
Keyless access is for [personal, non-commercial use](https://coinpaprika.com/api).
See [data use and privacy](https://github.com/10wpressure/cur/blob/master/docs/configuration.md#data-use-and-privacy) before integrating cur into another product.

```sh
cur 100 usd eur
cur 0.5 btc eur
cur 1 eth btc
```

## Install

Choose one method. All require `curl` on your `PATH`. Prebuilt binaries
support Apple Silicon Macs and x86-64 Linux with glibc.

| Method | Command |
| --- | --- |
| Homebrew | `brew install 10wpressure/tap/cur` |
| mise | `mise use -g github:10wpressure/cur@latest` |
| Cargo | `cargo install cur-cli --locked` |

For automatic Vorssaint or Raycast setup, download a [release archive](https://github.com/10wpressure/cur/releases/latest).
See the [installation guide](https://github.com/10wpressure/cur/blob/master/docs/installation.md)
for checksums, installer flags and upgrades.

### Build from source

With Rust, Cargo and a system linker installed, run `./install.sh` from
the project directory. See the [build instructions](https://github.com/10wpressure/cur/blob/master/docs/installation.md#build-from-source).

## Usage

Use `cur <amount> <from> <to>`. Codes are case-insensitive. Use a decimal
point or comma and omit thousands separators. Scripts and launchers can
pass the query as one argument, e.g. `cur '0.5 btc eur'`.

```sh
cur search sol    # Find symbols and provider IDs
cur duplicates    # List symbols shared by multiple assets
cur update        # Refresh both catalogs
cur doctor        # Inspect settings and cache locally (0.3.0)
cur --help        # Show usage and examples
cur --version     # Print the installed version
```

In 0.3.0, try `cur 100 usd eur rub pln` or
`cur '0.2 gram usd rub btc'`. PLN defaults to Polish zlotys.
Results appear on one line in input order.
With multiple targets, `--json` returns an ordered `results` array. Each item
has the usual conversion fields or `to` and `error`. A failed target keeps
the other results and sets the exit status to 1. Repeated targets share quotes.

Use `cur --offline 0.2 gram rub` in 0.3.0 to read only cached data, even
with zero TTLs. Stale prices show their age. `search` and `duplicates` also
work offline. `update` requires network access and rejects `--offline`.

### Calculate an amount (0.3.0)

For two sets of 100 and 50 PLN gift cards, run `cur '(100 + 50) * 2 pln usdt'`.
To check the cost of two USDT payments in zlotys, run `cur '20+4.5 usdt pln'`.
You can also write `cur '20+4.5 usdt to pln'` or `cur 100 pln to usdt eur`.
The optional word `to` is case-insensitive and reserved in conversions.
Use an alias for a ticker named TO. Use one source currency per expression. The calculator supports `+`, `-`,
`*`, `/` and parentheses. Multiplication and division come first. The final
amount must be finite and non-negative. Quote expressions in your shell.

### Historical rates (0.3.0)

```sh
cur '100+50 pln to usdt --date 2026-06-15'
cur 25 usdt to pln --date 2026-06-15
cur --json 100 usd eur --date 2026-01-03
```

Choose a completed UTC day. [Frankfurter](https://frankfurter.dev/) supplies
daily fiat rates. Crypto history is [powered by CoinPaprika](https://coinpaprika.com/)
and uses the 00:00 UTC price within the last year. If either rate is unavailable
for that date, the conversion fails. See [history and caching](https://github.com/10wpressure/cur/blob/master/docs/configuration.md#historical-rates)
for provider limits and offline use.

### JSON output

Add `--json` before or after a query for one object on stdout.

```sh
cur --json 0.5 btc eur
cur 100 usd btc --json | jq '.result'
```

<details>
<summary>Response fields and errors</summary>

Check `warnings` for stale or incomplete catalogs. Errors return an `error`
string and a nonzero exit status. Cache write diagnostics go to stderr.

- Conversions return `from` and `to` symbols, numeric `amount` and unrounded
  `result`. Each of `from_quote` and `to_quote` reports `provider`, `usd_price`,
  `age_seconds` and `stale`. USD has a price of 1 and a null provider.
  Crypto quotes include `observed_at` (Unix seconds) when supplied by the
  provider. `age_seconds` still measures time since download.
  Both quotes are null for zero amounts or conversions to the same asset.
  Historical conversions include `requested_date` on the response and
  `effective_date` on each non-null quote. For historical crypto,
  `observed_at` is the Unix timestamp at midnight UTC.
  Results using central bank or historical data also include a `sources` array for attribution.
- `search` and `duplicates` return `matches` with symbols, IDs and overrides.
  Alias searches also return `alias` with the target and resolved ID or error.
- `update` returns the number of distinct `symbols`.

</details>

## Configuration

Check `cur --help` for `default_target` before adding it to your config.
The published 0.2.0 binary rejects that key. To switch back, remove the
key or restore your previous config. See [switching versions](https://github.com/10wpressure/cur/blob/master/docs/installation.md#switching-versions).

Without a config file, `cur` uses the mappings bundled with your version.
These select the Romanian leu for RON and GRAM for TON. Run `cur search ron`
to see the choices. To select Ronin, edit `~/.config/cur/config.toml`.

```toml
[overrides]
RON = "ron-ronin-token"
```

A custom file replaces the bundled aliases and overrides. Start with the
example when changing providers or cache settings. Check `cur search ton` after
editing. Use GRAM for the former Toncoin. To select Tokamak Network, remove
the TON alias and set `TON = "ton-tokamak-network"` under `[overrides]`.

**Check `cur --version` before editing providers.** For 0.1.2, start with
[its config example](https://github.com/10wpressure/cur/blob/v0.1.2/config.example.toml).
This setting works on 0.1.2 and later and keeps direct bank requests off.

```toml
[providers]
fiat = ["frankfurter"]
```

In 0.2.0 and later, omitting `providers.fiat` or the entire file enables
Frankfurter followed by the [Bank of Russia](https://www.cbr.ru/development/SXML/)
and the [ECB](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.en.html).
An explicit list survives upgrades. Version 0.1.2 rejects `cbr` and `ecb`.

Read the [configuration guide](https://github.com/10wpressure/cur/blob/master/docs/configuration.md)
for aliases, provider order, cache lifetimes and offline behavior.

## Integrations

I use `cur` in the Vorssaint Command Bar. Type `cur 0.5 btc eur` and press
Return to copy the result. See the [launcher guide](https://github.com/10wpressure/cur/blob/master/docs/integrations.md)
for Vorssaint, Raycast and Alfred.

## License

Choose either [MIT](https://github.com/10wpressure/cur/blob/master/LICENSE-MIT)
or [Apache 2.0](https://github.com/10wpressure/cur/blob/master/LICENSE-APACHE).
