.PHONY: run demo scenario all eval report test test-rust up down

run:
	uvicorn doomvouch.main:app --reload --port 8000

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
