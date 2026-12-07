FROM python:3.12-slim

WORKDIR /app
COPY pyproject.toml README.md ./
COPY doomvouch ./doomvouch
COPY demo_target ./demo_target
RUN pip install --no-cache-dir .

EXPOSE 8000
CMD ["uvicorn", "doomvouch.main:app", "--host", "0.0.0.0", "--port", "8000"]
