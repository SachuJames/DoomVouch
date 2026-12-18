.PHONY: run demo scenario test up down

run:
	uvicorn doomvouch.main:app --reload --port 8000

demo:
	uvicorn demo_target.main:app --reload --port 8001

scenario:
	python -m doomvouch.scenarios

test:
	python -m pytest

up:
	docker compose up -d

down:
	docker compose down
