#!/bin/sh
# @raycast.schemaVersion 1
# @raycast.title Convert Currency
# @raycast.mode compact
# @raycast.argument1 { "type": "text", "placeholder": "100 USD BTC" }

exec "$HOME/.local/bin/cur" "$1"
