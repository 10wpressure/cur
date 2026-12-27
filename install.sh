#!/bin/sh
set -eu
CDPATH='' cd "$(dirname "$0")"

case "$#:${1-}" in
    0:) ;;
    1:--vorssaint)
        if [ "$(uname -s)" != Darwin ]; then
            echo "Vorssaint requires macOS" >&2
            exit 1
        fi
        ;;
    *) echo "Usage: ./install.sh [--vorssaint]" >&2; exit 2 ;;
esac

: "${HOME:?Set HOME before installing cur}"
command -v curl >/dev/null || { echo "cur requires curl in PATH" >&2; exit 1; }

bin="$HOME/.local/bin"
case ${XDG_CONFIG_HOME:-} in
    /*) config="$XDG_CONFIG_HOME/cur" ;;
    *)  config="$HOME/.config/cur" ;;
esac

cargo build --release --locked --target-dir target
mkdir -p "$bin" "$config"
install -m 755 target/release/cur "$bin/cur"
if [ ! -e "$config/config.toml" ]; then
    cp -n config.example.toml "$config/config.toml"
fi

if [ "${1-}" = --vorssaint ]; then
    /usr/bin/swift integrations/vorssaint/install.swift "$bin/cur"
fi

"$bin/cur" update
"$bin/cur" '100 usd btc'
