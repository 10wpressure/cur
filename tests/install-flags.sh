#!/bin/sh
set -eu
cd "$(dirname "$0")/.."

# Simulate Linux and stop at the build step without touching the real installation.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp" PATH="$tmp:$PATH" XDG_CONFIG_HOME="$tmp/config"
printf '#!/bin/sh\necho Linux\n' > "$tmp/uname"
printf '#!/bin/sh\nexit 42\n' > "$tmp/cargo"
chmod +x "$tmp/uname" "$tmp/cargo"

expect_status() {
    expected=$1
    shift
    status=0
    ./install.sh "$@" 2>"$tmp/error" || status=$?
    if [ "$status" -ne "$expected" ]; then
        echo "install.sh $* returned $status, expected $expected" >&2
        cat "$tmp/error" >&2
        exit 1
    fi
}

expect_status 42
expect_status 42 --no-integrations
expect_status 2 --unknown
for flag in --all --vorssaint --raycast; do
    expect_status 1 "$flag"
    expect_status 2 "$flag" --no-integrations
    expect_status 2 --no-integrations "$flag"
done
test ! -e "$HOME/.local"

# A source install should only ask the binary for its version.
cp install.sh Cargo.toml config.example.toml "$tmp/"
cd "$tmp"
mkdir -p target/release
printf '#!/bin/sh\nexit 0\n' > cargo
printf '#!/bin/sh\n[ "$1" = --version ] || exec curl\n' > target/release/cur
printf '#!/bin/sh\ntouch "$HOME/request"\nexit 1\n' > curl
chmod +x target/release/cur curl
expect_status 0
cmp config.example.toml "$XDG_CONFIG_HOME/cur/config.toml"
echo '# custom' > "$XDG_CONFIG_HOME/cur/config.toml"
expect_status 0
test "$(cat "$XDG_CONFIG_HOME/cur/config.toml")" = '# custom'
test ! -e "$HOME/request"
