#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

target=${1:?Pass the native Rust target}
version=$(cargo metadata --no-deps --locked --format-version 1 | jq -er '.packages[0].version')
test "${GITHUB_REF_NAME:-v$version}" = "v$version"
test "$(rustc -vV | sed -n 's/^host: //p')" = "$target"
cargo build --locked --release --bin cur --target "$target"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
name="cur-$target"
dir="$tmp/$name"
mkdir -p "$dir/bin"
cp "target/$target/release/cur" "$dir/bin/"
cp install.sh config.example.toml README.md LICENSE-* "$dir/"
if [[ $target == aarch64-apple-darwin ]]; then
    mkdir -p "$dir/integrations/"{raycast,vorssaint}
    cp integrations/raycast/cur.sh "$dir/integrations/raycast/"
    swiftc -O integrations/vorssaint/install.swift -o "$dir/integrations/vorssaint/install"
fi

cargo metadata --locked --format-version 1 |
    jq -r '.packages[] | select(.source) | .manifest_path' |
    while IFS= read -r manifest; do
        dep=$(dirname "$manifest")
        printf '\n%s\n\n' "$(basename "$dep")"
        cat "$dep"/LICENSE*
    done > "$dir/THIRD-PARTY-NOTICES"

archive="target/$name.tar.gz"
COPYFILE_DISABLE=1 tar -czf "$archive" -C "$tmp" "$name"
mkdir "$tmp/check"
tar -xzf "$archive" -C "$tmp/check"
cd "$tmp/check/$name"
# mise puts this directory on PATH. Keep the installer and helpers out of it.
test "$(ls -A bin)" = cur
export HOME="$tmp/test home" XDG_CONFIG_HOME="$tmp/config" PATH=/usr/bin:/bin
./install.sh
test "$("$HOME/.local/bin/cur" --version)" = "cur $version"
cmp config.example.toml "$XDG_CONFIG_HOME/cur/config.toml"
echo '# custom' > "$XDG_CONFIG_HOME/cur/config.toml"
./install.sh --no-integrations
grep -qx '# custom' "$XDG_CONFIG_HOME/cur/config.toml"
if [[ $target == aarch64-apple-darwin ]]; then
    test -x integrations/raycast/cur.sh
    if integrations/vorssaint/install 2> "$tmp/error"; then exit 1; fi
    grep -q 'Expected the path' "$tmp/error"
fi
