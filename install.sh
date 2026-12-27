#!/bin/sh
set -eu
CDPATH='' cd "$(dirname "$0")"

vorssaint=false
raycast=false
for option in "$@"; do
    case "$option" in
        --vorssaint) vorssaint=true ;;
        --raycast) raycast=true ;;
        *) echo "Usage: ./install.sh [--vorssaint] [--raycast]" >&2; exit 2 ;;
    esac
done
if [ "$#" -gt 0 ] && [ "$(uname -s)" != Darwin ]; then
    echo "Launcher integrations require macOS" >&2
    exit 1
fi

: "${HOME:?Set HOME before installing cur}"
command -v curl >/dev/null || { echo "cur requires curl in PATH" >&2; exit 1; }

bin="$HOME/.local/bin"
case ${XDG_CONFIG_HOME:-} in
    /*) config_home="$XDG_CONFIG_HOME" ;;
    *)  config_home="$HOME/.config" ;;
esac
config="$config_home/cur"

cargo build --release --locked --target-dir target
mkdir -p "$bin" "$config"
install -m 755 target/release/cur "$bin/cur"
if [ ! -e "$config/config.toml" ]; then
    cp -n config.example.toml "$config/config.toml"
fi

if "$vorssaint"; then
    /usr/bin/swift integrations/vorssaint/install.swift "$bin/cur"
fi
if "$raycast"; then
    scripts="${RAYCAST_SCRIPT_DIR:-$config_home/raycast/scripts}"
    dest="$scripts/cur.sh"
    mkdir -p "$scripts"
    if [ ! -e "$dest" ] && [ ! -L "$dest" ]; then
        cp -n integrations/raycast/cur.sh "$dest"
    fi
    if [ -L "$dest" ] || [ ! -f "$dest" ] || ! cmp -s integrations/raycast/cur.sh "$dest"; then
        echo "Raycast: refusing to replace $dest. Choose another RAYCAST_SCRIPT_DIR." >&2
        exit 1
    fi
    [ -x "$dest" ] || chmod +x "$dest"
    echo "Raycast: installed Convert Currency at $dest"
    echo "If needed, use Add Script Directory in Raycast settings to add $scripts"
fi

"$bin/cur" update
"$bin/cur" '100 usd btc'
