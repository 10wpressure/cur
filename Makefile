.PHONY: build install install-all install-vorssaint install-raycast

build:
	cargo build --release --locked --target-dir target

install:
	./install.sh

install-all:
	./install.sh --all

install-vorssaint:
	./install.sh --vorssaint

install-raycast:
	./install.sh --raycast
