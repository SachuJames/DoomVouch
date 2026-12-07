from fastapi import FastAPI

from doomvouch import __version__
from doomvouch.config import Settings

app = FastAPI(title="DoomVouch", version=__version__)
app.state.settings = Settings.from_env()


@app.get("/health")
def health():
    return {"status": "ok", "version": __version__}
