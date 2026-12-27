.PHONY: build install install-vorssaint install-raycast

build:
	cargo build --release --locked --target-dir target

install:
	./install.sh

install-vorssaint:
	./install.sh --vorssaint

install-raycast:
	./install.sh --raycast
