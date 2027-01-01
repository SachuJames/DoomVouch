.PHONY: demo scenario all eval report list test test-rust up down

demo:
	uvicorn demo_target.main:app --reload --port 8001

scenario:
	cargo run --quiet --manifest-path engine/Cargo.toml

all:
	cargo run --quiet --manifest-path engine/Cargo.toml -- --all

eval:
	cargo run --quiet --manifest-path engine/Cargo.toml -- --eval

report:
	cargo run --quiet --manifest-path engine/Cargo.toml -- --report

test:
	python -m pytest

test-rust:
	cargo test --manifest-path engine/Cargo.toml

up:
	docker compose up -d

down:
	docker compose down

list:
	cargo run --quiet --manifest-path engine/Cargo.toml -- --list
