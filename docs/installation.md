# Installing cur

Choose a package manager for the CLI alone or use the archive installer
to set up macOS launchers. All methods require `curl` on your `PATH`.
Run `cur --version` to check the installation and `cur 100 usd btc` to
fetch your first rates. The first conversion needs internet access.

## Switching versions

Run these checks on the actual executables used by your shell and launcher.
Use their absolute paths in place of `cur` if they differ.

```sh
command -v cur
cur --version
cur --help | grep -F default_target
```

A `-dev` version identifies a development build. Some early builds from
source still report 0.2.0, so use the help check before enabling the new
key. If it prints nothing, leave `default_target` out of the shared file.

Before editing, save a copy of `~/.config/cur/config.toml` (or the file under
an absolute `$XDG_CONFIG_HOME`). The installer keeps an existing config.
To go back to [v0.2.0](https://github.com/10wpressure/cur/releases/tag/v0.2.0),
remove just the top-level `default_target` line or restore the saved file.
Keep your providers, aliases and overrides. To keep PLN tied to zlotys in
both versions, set `PLN = "fiat:PLN"` under `[overrides]`. Check
`cur search ton` and use an explicit target such as `cur 1 usd eur`.

## Package managers

Homebrew and mise use the binaries listed under [Release archives](#release-archives).
Cargo compiles the CLI. These methods leave launcher settings and your
[configuration](configuration.md) untouched. Without a config file the CLI
uses the same mappings as a fresh archive or source install.

### Homebrew

```sh
brew install 10wpressure/tap/cur
```

To upgrade, run `brew update` and `brew upgrade 10wpressure/tap/cur`.
The [tap](https://github.com/10wpressure/homebrew-tap#cur) installs an
example config at `$(brew --prefix cur)/share/cur/config.example.toml`.

### mise

```sh
mise use -g github:10wpressure/cur@latest
```

The [GitHub backend](https://mise.jdx.dev/dev-tools/backends/github.html)
selects the latest eligible release. Run `cur --version` before choosing a
configuration example. To pin a published version, replace `@latest` with
its version, for example `@0.1.2`. For versions before 0.1.2,
use `'github:10wpressure/cur[filter_bins=cur]@0.1.1'` to keep `install.sh`
off your `PATH`.

### Cargo

With Rust, Cargo and a system linker installed, run

```sh
cargo install cur-cli --locked
```

The [cur-cli package](https://crates.io/crates/cur-cli) installs the `cur` executable.

## Release archives

Download the archive for your machine and `SHA256SUMS` from the same
[GitHub release](https://github.com/10wpressure/cur/releases/latest).
The macOS binaries are not notarized by Apple.

| Platform | Archive |
| --- | --- |
| macOS on Apple Silicon | `cur-aarch64-apple-darwin.tar.gz` |
| Linux x86-64 (glibc, built on Ubuntu 24.04) | `cur-x86_64-unknown-linux-gnu.tar.gz` |

Run the command for your platform in the download directory. Compare the
hash with the entry for that filename in `SHA256SUMS` before extracting.

```sh
# macOS
shasum -a 256 cur-aarch64-apple-darwin.tar.gz

# Linux
sha256sum cur-x86_64-unknown-linux-gnu.tar.gz
```

Extract the archive, open the extracted directory in Terminal and choose
one command. No Rust toolchain is needed.

```sh
./install.sh                     # CLI only
./install.sh --no-integrations   # Explicit CLI-only install
./install.sh --vorssaint         # CLI and Vorssaint on macOS
./install.sh --raycast           # CLI and Raycast on macOS
./install.sh --all               # CLI and both launchers on macOS
```

Use `--no-integrations` on its own. It leaves existing shortcuts untouched.
You can combine `--vorssaint` and `--raycast` or use `--all`. Quit Vorssaint
before the first registration. Raycast may need you to add the script
directory once. See [launcher setup](integrations.md) for details.

The installer writes `~/.local/bin/cur` and creates the config from the
example only if missing. To upgrade, run the installer from the new archive.
If your shell cannot find `cur`, add this line to your shell profile.

```sh
export PATH="$HOME/.local/bin:$PATH"
```

If you have multiple installations, `command -v cur` shows which one your
shell will use.

## Build from source

Install Rust, Cargo, a system linker and `curl`. Then run

```sh
git clone https://github.com/10wpressure/cur.git
cd cur
./install.sh
```

The source installer accepts the same [flags](#release-archives) as the
archive installer. Neither installer contacts rate providers. Cargo may need
to download dependencies. Run `cur update` to refresh both catalogs explicitly.
To build just the executable without installing it,
run `cargo build --release --locked`. The binary is `target/release/cur`.

If you use a task runner, pick one of these shortcuts to the same installer.

```sh
make install
mise run install   # mise also manages Rust
just install
```

Replace `install` with `install-vorssaint`, `install-raycast` or `install-all`
to register launchers. If mise asks for trust, review `mise.toml` and run
`mise trust` in the project directory.
