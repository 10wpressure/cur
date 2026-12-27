.PHONY: build install

config_dir := $(HOME)/.config/vorssaint-cur

build:
	cargo build --release --locked --target-dir target

install: build
	mkdir -p "$(HOME)/.local/bin" "$(config_dir)"
	install -m 755 target/release/cur "$(HOME)/.local/bin/cur"
	test -e "$(config_dir)/config.toml" || cp -n config.example.toml "$(config_dir)/config.toml"
	"$(HOME)/.local/bin/cur" update
	"$(HOME)/.local/bin/cur" '100 usd btc'
