.PHONY: build install install-vorssaint

build:
	cargo build --release --locked --target-dir target

install:
	./install.sh

install-vorssaint:
	./install.sh --vorssaint
