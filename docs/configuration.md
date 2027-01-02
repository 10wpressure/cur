# Configuring cur

Edit `~/.config/cur/config.toml` to set your aliases and preferred IDs.
If `XDG_CONFIG_HOME` is an absolute path, the installer and CLI use
`$XDG_CONFIG_HOME/cur/config.toml` instead. The file is optional and
`cur` reads it on every run.

Without a file, `cur` uses the bundled [example configuration](../config.example.toml).
The [installer](installation.md#release-archives) copies it only if missing.
An existing file defines the entire set of aliases and overrides, even if
empty. Start from the example to keep its mappings when changing other settings.

## Local diagnostics (0.3.0)

Run `cur doctor` or `cur --json doctor` to check which executable, configuration
and cache this invocation uses. The report shows provider order, timeouts,
TTLs in seconds, catalog ages and aggregate quote counts in `rates/` across
all providers. It reads local files only. It cannot confirm API availability.

Missing or stale data is normal and exits 0. Exit 1 indicates a configuration
error, an invalid or unreadable catalog, or a cache read error such as a
broken quote file. `quotes.errors` counts rejected rows in readable fiat
snapshots and counts an unreadable, malformed or empty file once. Valid
rows still contribute to the fresh or stale totals. If settings cannot be
loaded, freshness is unknown. An invalid `default_target` produces a warning
and exit 1 in doctor. Explicit conversions still work. The check covers
syntax only. Use `cur search` to verify the symbol. Check the
reported path and compare the file with [config.example.toml](../config.example.toml).
Review local paths before sharing a report.

## Default destination (0.3.0)

Check `cur --help` for `default_target` on each installation first.
The 0.2.0 release rejects this key even for a query with an explicit target.
See [switching versions](installation.md#switching-versions) for rollback.

Add `default_target = "RUB"` at the top of the file before the first
table. Then `cur 0.2 gram` means `cur 0.2 gram rub`. An explicit destination
always wins. Aliases and overrides work as usual. Copy the full example
first to keep the bundled mappings. Leave the option unset to require a
destination.

Keep the leading dollar sign on tickers such as `$MICHI`. Quote the query
in a shell to avoid variable expansion, for example `cur '1 $MICHI usd'`.
In `cur '10$ $MICHI'` the suffix means USD and the prefix belongs to the token.

## Resolve a shared symbol

In 0.3.0, `PLN` defaults to Polish zlotys (`fiat:PLN`) even with
an older config. An explicit override takes precedence. If the selected ID
is missing, cur stops that conversion. Use `cur search pln` to check IDs.

```sh
cur search ron
cur duplicates
```

Search accepts a symbol or ID and puts exact symbol matches first. The duplicate
list includes symbols with overrides. For example, RON can mean the Romanian
leu or the Ronin token. To select the leu and use XBT as an alias for BTC,
add the following entries. If a section already exists, add the keys there.

```toml
[aliases]
XBT = "BTC"

[overrides]
RON = "fiat:RON"
```

Use uppercase keys. The converter follows aliases first, then checks for an
explicit ID. Without an override, the symbol must have exactly one match.
For example, set `RON = "ron-ronin-token"` to select Ronin instead of the
Romanian leu. A missing or mismatched ID produces an error.

By default `TON` maps to `GRAM` (formerly Toncoin), `XBT` to `BTC` and
`SOL` to Solana. Without an alias or override for TON, cur asks you to choose explicitly.
To select Tokamak Network, remove the `TON` alias and
set `TON = "ton-tokamak-network"` under `[overrides]`.

## Rates and providers

The converter estimates values using USD cross rates. USDT has its own quote.
Only catalog and rate requests go to the providers. The amount stays on your machine.

[CoinPaprika](https://docs.coinpaprika.com/api-reference/tickers/get-tickers-for-all-active-coins)
supplies the coins available through its public API.
[Frankfurter](https://frankfurter.dev/) supplies currencies and metals.
**Version 0.1.2** supports only `fiat = ["frankfurter"]`. Use the
[0.1.2 example](https://github.com/10wpressure/cur/blob/v0.1.2/config.example.toml)
with that binary. Keep the explicit list when upgrading to avoid direct
requests to banks.

**Version 0.2.0 and later** use the following provider order when the corresponding
setting is missing, including after an upgrade. The example also shows how
to map an asset to a CoinGecko ID.

```toml
[providers]
crypto = ["coinpaprika", "coingecko"]
fiat = ["frankfurter", "cbr", "ecb"]

[coingecko]
btc-bitcoin = "bitcoin"
```

For each asset, `cur` checks the enabled providers' caches in order. Only
if none has a fresh quote does it try their APIs in the same order. A fresh
fallback quote can delay retrying the first API until the quote expires.
If all fail, it uses the most recent cached quote among the configured
providers and reports its age. Each provider has its own cache.
Set `crypto = ["coinpaprika"]` to turn off fallback, or reverse the order
to prefer [CoinGecko](https://docs.coingecko.com/reference/simple-price).
Keyless requests are [rate limited](https://docs.coingecko.com/docs/errors-and-rate-limits).

Frankfurter must come first for fiat. Remove or reorder the optional
`cbr` and `ecb` entries to choose which central banks to contact. Older
installations that specify only `["frankfurter"]` keep that behavior.
A backup fills missing quotes without replacing a successful primary quote.
The two legs can have different sources. Each bank supplies one table per
refresh. Neither bank supplies metals.

- [Bank of Russia](https://www.cbr.ru/development/SXML/) rates are in RUB per
  nominal quantity. The converter requests the effective rates for the UTC
  date and derives USD prices per unit. Keep the [source link](https://www.cbr.ru/user_agreement/)
  when quoting the data.
- [ECB reference rates](https://www.ecb.europa.eu/stats/policy_and_exchange_rates/euro_reference_exchange_rates/html/index.en.html)
  are units per EUR and exclude RUB. The USD prices and conversions are
  derived by cur. Follow the [ECB reuse terms](https://www.ecb.europa.eu/services/using-our-site/disclaimer/html/index.en.html)
  when sharing results.

Text output credits each bank used, including on cache hits. JSON includes
the bank IDs in the quotes and the credits in `sources`.

Catalogs still come from CoinPaprika and Frankfurter. A CoinGecko quote
requires an exact [ID mapping](../src/providers/coingecko.toml). The optional
`[coingecko]` table adds or replaces mappings by CoinPaprika ID. Check
the [CoinGecko ID](https://docs.coingecko.com/demo/reference/coins-list)
carefully, since unrelated coins can share a symbol. When CoinGecko is enabled, each CoinGecko ID must belong to one CoinPaprika
ID across the combined mappings. If an upgrade reports a conflict, remove
the conflicting custom entry or correct its ID. Use aliases for different
names of the same asset. Unmapped assets skip
CoinGecko. With no coin catalog at all, supported built-in symbol/ID pairs
explicitly pinned in `[overrides]` can still be used when CoinGecko is enabled.

## Data use and privacy

[Powered by CoinPaprika](https://coinpaprika.com). The licenses for cur's
source code cover the software. Providers set separate terms for their data.

Each installation contacts providers directly. The crypto catalog uses
CoinPaprika even when you select CoinGecko for prices. Providers can see
your IP address, requested asset IDs and dates. Amounts and expressions stay
local. The cache can reveal which assets and dates you looked up. Use
`cur doctor` to locate it and `--offline` to prevent network calls.

CoinPaprika's [keyless plan](https://coinpaprika.com/api) covers personal,
non-commercial use. Its [API terms](https://coinpaprika.com/terms-api)
address credit, refresh intervals, storage, redistribution and products
offered to others. Keep the credit and link visible in integrations.
Check the plan and terms before commercial use or sharing data.

The default quote TTL is five minutes. The catalog stores symbols and IDs
for a day, without the bulk prices. Offline and fallback results can be
older than the provider's refresh interval. Check ages and warnings.
All conversions are estimates. An exchange may execute at a different price.

## Historical rates

In 0.3.0, add `--date YYYY-MM-DD` to a conversion. Use a
completed UTC day. Symbols follow the current catalogs, aliases and exact
overrides. Check the ID with `cur search` if a coin changed names. A delisted
asset may be unavailable. The amount is calculated locally.

- [Frankfurter](https://frankfurter.dev/) supplies one daily USD table.
  Each requested currency must have a row for the exact date, including on
  weekends. Direct bank endpoints are never used for dated conversions.
- Crypto history is [powered by CoinPaprika](https://coinpaprika.com/).
  Enable `coinpaprika` in `providers.crypto` to use it. The CLI requests a
  [daily price by coin ID](https://docs.coinpaprika.com/api-reference/tickers/get-historical-ticks-for-a-specific-coin)
  at 00:00 UTC within the last 365 days. Free access is for
  [personal, non-commercial use](https://docs.coinpaprika.com/faq). The
  provider's [history window](https://coinpaprika.com/api/historical-data)
  and each coin's coverage can further limit availability.
- Mixed pairs combine a daily rate with a midnight price. The result is an
  estimate for that day. No current price or neighboring day can fill a gap.

The usual symbol catalogs are shared. Historical quotes use a separate
`history/v1/YYYY-MM-DD/` directory under the cache. Reuse lasts for
`fiat_ttl` or `crypto_ttl` seconds, capped at 300 seconds for crypto.
A zero TTL disables reuse and storage of new historical quotes for that kind.
With `--offline`, the exact date must still be in cache and within its TTL.
`cur doctor` counts only the regular quote files under `rates/`.

## Cache and timeouts

Refreshes happen when you run `cur`. There is no background polling.
`cur update` refreshes both catalogs immediately. Quotes refresh on demand.

| Setting | Default in seconds | Refresh after |
| --- | ---: | --- |
| `crypto_ttl` | 300 | 5 minutes |
| `fiat_ttl` | 21600 | 6 hours for currencies and metals |
| `catalog_ttl` | 86400 | 24 hours |

```toml
[cache]
crypto_ttl = 300
fiat_ttl = 21600
catalog_ttl = 86400

[network]
timeout = 2
```

Set a TTL to zero to try a refresh on every request while keeping cached
values for outages. The HTTP timeout must be a positive integer in seconds.
If cached prices cover the conversion, quote refreshes share this time
limit with catalog loading. Each provider gets half the remaining time
when another provider can help. Once the budget runs out, cur returns
the cached prices with a warning.

Missing prices still get a chance to load. A crypto asset without a usable
cache gets the full timeout per provider. If any required fiat price is
missing, the fiat providers share a new timeout. A first conversion can
therefore take longer. Catalogs load in parallel with their own timeouts,
including during an explicit `cur update`.

On macOS, the cache lives in `~/Library/Caches/cur/`. On Linux, it follows
the [XDG defaults](https://specifications.freedesktop.org/basedir/latest/),
using `~/.cache/cur/` or `$XDG_CACHE_HOME/cur/` for an absolute override.

One [Frankfurter request](https://api.frankfurter.dev/v2/rates?base=USD)
refreshes all available currencies and metals, even when both sides of a
conversion need a quote. After `cur 1 usd rub`, you can try `cur 1 eur pln`
offline if the catalogs and both rates were cached.

When a conversion downloads the CoinPaprika catalog, it can use prices
from that response for the requested IDs. Provider order, quote cache
checks and price timestamps still apply. Missing or invalid prices trigger
the usual quote request. Catalog files never store prices. USD itself
needs no quote request.

Each snapshot stores the rate date separately from the download time.
To allow for weekends and holidays, cur accepts rates dated today or up to
seven days earlier (UTC). Future rates are rejected. Older cached observations are available as stale quotes.
A refresh keeps the previous value and download time for missing or older
observations. Earlier per-currency cache files still work during an outage.

## When a provider is unavailable

If a catalog refresh fails, `cur` uses the last valid copy and waits up to
60 seconds before retrying that catalog on a later run. A shorter
`catalog_ttl` caps the wait. Each catalog retries independently. With no
usable copy, a zero catalog TTL or an explicit `cur update`, `cur` tries
the network immediately.

After a failed crypto price request, cur waits up to 10 seconds before
retrying that provider and asset if a cached price is available. A shorter
`crypto_ttl` caps the wait. This can delay noticing a provider's recovery.
A fresh price or a working fallback still takes precedence. With no usable
price or a zero TTL, the next request can retry immediately. This applies
only to current crypto prices. Offline conversions never record failures.

A stale catalog warning concerns the list of symbols and IDs. Quotes have
their own freshness checks. If a quote refresh fails, `cur` can use a cached
price and reports its age separately. Age measures time since download.
The provider's rate may be older.

For crypto, cur checks [CoinPaprika's last_updated](https://docs.coinpaprika.com/api-reference/tickers/get-ticker-for-a-specific-coin)
and [CoinGecko's last_updated_at](https://docs.coingecko.com/reference/simple-price).
Cur skips a price more than one hour old or more than one minute ahead of
the local clock and tries the next provider. These limits are independent
of the cache TTL. A cached price older than that limit can still be used
as a stale fallback.

JSON includes `observed_at` in Unix seconds when known. Legacy caches and
responses without a timestamp use download age alone. A missing or earlier
timestamp cannot replace a known observation for the same provider and ID.
Malformed timestamps are rejected.

If one catalog is unavailable and has no usable cache, `cur` uses the
remaining catalog and flags the missing one. USD remains available as the
base currency. Search results and duplicate detection then cover only the
available data. A configured override must still match. `cur update` fails
unless both catalogs refresh.

When a catalog is missing, `BOB`, `ERN`, `LKR`, `MAD`, `MNT`, `RON`, `SCR`, `SOS` and `SYP`
require a matching override because fiat and crypto assets have shared
these symbols. This safeguard covers known overlaps only. Pin any other
shared symbols you use, since a missing catalog can hide new conflicts.
