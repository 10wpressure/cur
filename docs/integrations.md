# Using cur with macOS launchers

The [archive and source installers](installation.md) put the CLI in
`~/.local/bin/cur`. Use that path in the examples below. If you installed
via Homebrew, mise or Cargo, run `command -v cur` and use the absolute path
it prints for manual setup. Launchers may have a different `PATH` from
your terminal.

Crypto catalog and prices · [Powered by CoinPaprika](https://coinpaprika.com).
See [data use and privacy](configuration.md#data-use-and-privacy). The same
provider settings and local cache apply in the terminal and the launcher.

## Vorssaint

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

On master after 0.2.0, type `cur 100$ rub`, `cur 25€ usd` or `cur 500₽ eur`.
The suffixes mean USD, EUR and RUB respectively. In a shell, quote the query
as `cur '100$ rub'`. Use one target or omit it if you set `default_target`.
For multiple targets, spell out the source as in `cur 100 usd eur rub`.

For gift cards, type `cur (100 + 50) * 2 pln usdt` in the Command Bar.
Use `cur 20+4,5 usdt to pln` for the reverse direction. You can omit `to`.
Append `--date 2026-06-15` to use that day’s reference prices.

The macOS archive includes a prebuilt registration helper. Building the
[helper](../integrations/vorssaint/install.swift) from source requires Swift
from the Xcode Command Line Tools. It uses the shortcut format in
[Vorssaint 3.4.7](https://github.com/vorssaint/vorssaint-utils/blob/v3.4.7/Sources/Vorssaint/Services/CommandBar/CommandBarLinks.swift).
It adds `cur` to `commandBarLinks` once. If another shortcut already uses
that name, registration stops without replacing it.

For manual setup, open **Settings → Command Bar → Your Shortcuts → Add Shortcut → Script**.
Name it `cur`, select the executable shown by `command -v cur`, and leave
both options unchecked.
After editing the currency config, reopen the Command Bar to clear its
cached result for the same query.

## Raycast

Run `./install.sh --raycast` on macOS to copy the
[Script Command](../integrations/raycast/cur.sh) to `~/.config/raycast/scripts/cur.sh`.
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

For manual setup, copy the Script Command to a registered directory and
change `$HOME/.local/bin/cur` in its last line to the path of your executable.

## Alfred

Create a workflow with a [Keyword](https://www.alfredapp.com/help/workflows/inputs/keyword/)
named `cur` and a required argument. Connect it to a
[Run Script](https://www.alfredapp.com/help/workflows/actions/run-script/)
action using `/bin/bash` **with input as argv**.

```sh
exec "$HOME/.local/bin/cur" "$1"
```

Connect the result to [Copy to Clipboard](https://www.alfredapp.com/help/workflows/outputs/copy-to-clipboard/)
with `{query}` as the text. Try `cur 0.5 btc eur` in Alfred.
