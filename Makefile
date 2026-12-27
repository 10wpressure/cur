.PHONY: build install

build:
	cargo build --release --locked --target-dir target

install:
	./install.sh
