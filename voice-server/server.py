"""Local voice server for James: Qwen3-TTS on this PC's graphics card.

James starts this process and talks to it over HTTP on 127.0.0.1 only. Every request needs the
token James passes at start, so other programs and web pages on this PC cannot use the server.

    python server.py --port 47811 --token <secret> [--model Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice]

Endpoints:
    GET  /health            -> {"ready": bool, "model": str, "device": str, "error": str}
    POST /speak             JSON {"text", "speaker"?, "instruct"?, "language"?} -> audio/wav
"""

from __future__ import annotations

import argparse
import hmac
import io
import json
import sys
import threading
import traceback
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MAX_TEXT = 2000
SPEAKERS = {"Ryan", "Aiden", "Serena", "Vivian", "Uncle_Fu", "Dylan", "Eric", "Ono_Anna", "Sohee"}
LANGUAGES = {"German", "English", "Auto"}

state = {"model": None, "ready": False, "error": "", "name": "", "device": ""}
generate_lock = threading.Lock()


def load_model(name: str) -> None:
    """Loads the model in the background so /health answers immediately."""
    try:
        import torch
        from qwen_tts import Qwen3TTSModel

        cuda = torch.cuda.is_available()
        state["device"] = torch.cuda.get_device_name(0) if cuda else "cpu"
        model = Qwen3TTSModel.from_pretrained(
            name,
            device_map="cuda:0" if cuda else "cpu",
            dtype=torch.bfloat16 if cuda else torch.float32,
            attn_implementation="sdpa",
        )
        # The first synthesis also checks that this device can run the model.
        model.generate_custom_voice(text="Hallo.", language="German", speaker="Ryan")
        state.update(model=model, name=name, error="", ready=True)
        print("READY", flush=True)
    except Exception as error:  # reported through /health
        state.update(model=None, ready=False, error=f"{type(error).__name__}: {error}")
        traceback.print_exc()


def wav_bytes(samples, rate: int) -> bytes:
    import numpy as np
    import soundfile as sf

    buffer = io.BytesIO()
    sf.write(buffer, np.asarray(samples, dtype="float32"), rate, format="WAV", subtype="PCM_16")
    return buffer.getvalue()


class Handler(BaseHTTPRequestHandler):
    token = ""

    def log_message(self, *args) -> None:  # keep the console quiet
        pass

    def _authorized(self) -> bool:
        given = self.headers.get("Authorization", "").removeprefix("Bearer ").strip()
        return bool(self.token) and hmac.compare_digest(given, self.token)

    def _json(self, status: int, body: dict) -> None:
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self) -> None:
        if not self._authorized():
            return self._json(401, {"error": "unauthorized"})
        if self.path != "/health":
            return self._json(404, {"error": "not found"})
        self._json(200, {"ready": state["ready"], "model": state["name"], "device": state["device"], "error": state["error"]})

    def do_POST(self) -> None:
        if not self._authorized():
            return self._json(401, {"error": "unauthorized"})
        if self.path != "/speak":
            return self._json(404, {"error": "not found"})
        if not state["ready"]:
            return self._json(503, {"error": state["error"] or "Die Stimme lädt noch."})
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if length <= 0 or length > 64_000:
                return self._json(400, {"error": "Ungültige Anfrage."})
            request = json.loads(self.rfile.read(length))
        except (ValueError, RecursionError):
            return self._json(400, {"error": "Ungültige Anfrage."})
        if not isinstance(request, dict):
            return self._json(400, {"error": "JSON-Objekt erwartet."})
        text = request.get("text")
        speaker = request.get("speaker", "Ryan")
        language = request.get("language", "German")
        instruct = request.get("instruct", "")
        if not (isinstance(text, str) and 0 < len(text.strip()) <= MAX_TEXT
                and isinstance(speaker, str) and speaker in SPEAKERS
                and isinstance(language, str) and language in LANGUAGES
                and isinstance(instruct, str)):
            return self._json(400, {"error": "Ungültiger Text, Sprecher oder Sprache."})
        kwargs = {"text": text.strip(), "language": language, "speaker": speaker}
        if instruct:
            kwargs["instruct"] = instruct[:300]
        try:
            with generate_lock:
                wavs, rate = state["model"].generate_custom_voice(**kwargs)
            data = wav_bytes(wavs[0], rate)
        except Exception as error:
            traceback.print_exc()
            return self._json(500, {"error": f"{type(error).__name__}: {error}"})
        self.send_response(200)
        self.send_header("Content-Type", "audio/wav")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def exit_with_parent(pid: int) -> None:
    """Ends this server when James ends, so no process keeps the graphics memory."""
    import os

    if os.name == "nt":
        import ctypes

        synchronize = 0x00100000
        handle = ctypes.windll.kernel32.OpenProcess(synchronize, False, pid)
        if not handle:
            return  # parent unknown: keep running until James ends the process itself
        ctypes.windll.kernel32.WaitForSingleObject(handle, 0xFFFFFFFF)
        os._exit(0)
    import time

    while True:
        try:
            os.kill(pid, 0)
        except OSError:
            os._exit(0)
        time.sleep(2)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, required=True)
    parser.add_argument("--token", required=True)
    parser.add_argument("--model", default="Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice")
    parser.add_argument("--parent", type=int, default=0)
    args = parser.parse_args()
    if len(args.token) < 16:
        sys.exit("token too short")
    if args.parent:
        threading.Thread(target=exit_with_parent, args=(args.parent,), daemon=True).start()
    Handler.token = args.token
    with ThreadingHTTPServer(("127.0.0.1", args.port), Handler) as server:
        threading.Thread(target=load_model, args=(args.model,), daemon=True).start()
        print(f"LISTENING {args.port}", flush=True)
        server.serve_forever()


if __name__ == "__main__":
    main()
