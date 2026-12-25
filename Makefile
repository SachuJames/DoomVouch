.PHONY: run demo scenario scenario-rust eval test test-rust up down

run:
	uvicorn doomvouch.main:app --reload --port 8000

demo:
	uvicorn demo_target.main:app --reload --port 8001

scenario:
	python -m doomvouch.scenarios

scenario-rust:
	cargo run --quiet --manifest-path engine/Cargo.toml

eval:
	cargo run --quiet --manifest-path engine/Cargo.toml -- --eval

test:
	python -m pytest

test-rust:
	cargo test --manifest-path engine/Cargo.toml

up:
	docker compose up -d

down:
	docker compose down
