ifeq ($(OS),Windows_NT)
SHELL := $(shell git --exec-path)/../../../bin/bash.exe
endif

.PHONY: check
check:
	cargo fmt --all -- --check
	cargo clippy --all-targets -- -D warnings
	cargo test
	cargo build

.PHONY: verify-media
verify-media:
	cargo build --locked
	cargo test --locked --bin cartoon-lipsync gui::qa::gestures_preserve_inactive_layer_and_export_snapshot -- --exact
	python scripts/verify_media.py

.PHONY: release
release:
	python -B scripts/build_release.py
