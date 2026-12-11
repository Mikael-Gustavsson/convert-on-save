"""Gemensam kärna för CPU-modellservrarna (WP10): ett litet OpenAI-kompatibelt API.

Servrarna (`granite_server.py`, `svg_server.py`) behöver bara det som `docling-rs-serve`
och `docmirror` faktiskt skickar, så API:t är medvetet smalt:

- `GET /health`: 200 när servern tar emot anrop (modellen laddad, eller avlastad efter
  tomgång och laddas igen vid nästa anrop), 503 under första laddningen, 500 om
  laddningen misslyckades.
- `GET /v1/models`: den serverade modellen (`docmirror` kontrollerar namnet).
- `POST /v1/chat/completions`: icke-strömmande `chat.completion`.

Ett anrop i taget: modellen ligger bakom ett lås (kön är trådarna som väntar på det).
Med `MODEL_IDLE_UNLOAD_SECS` > 0 släpps modellen efter så lång tomgång och laddas igen
vid nästa anrop (förberedelse för WP11). `API_KEY` kräver `Authorization: Bearer`.

Bara standardbiblioteket: inget webbramverk att låsa och granska.
"""

from __future__ import annotations

import base64
import binascii
import ctypes
import gc
import hmac
import json
import os
import sys
import threading
import time
import uuid
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Generic, Protocol, TypeVar

#: Största begäranskropp (en sida som PNG-data-URL är några MB).
MAX_BODY_BYTES = 64 * 1024 * 1024

T = TypeVar("T")


class ApiError(Exception):
    """Fel som blir ett OpenAI-liknande felsvar med given HTTP-status."""

    def __init__(self, status: int, message: str) -> None:
        super().__init__(message)
        self.status = status
        self.message = message


def log(event: str, **fields: Any) -> None:
    """En JSON-rad på stdout (aldrig prompt, bild eller nyckel)."""
    record = {"ts": round(time.time(), 3), "event": event, **fields}
    print(json.dumps(record, ensure_ascii=False), flush=True)


def env_float(name: str, default: float, environ: dict[str, str] | None = None) -> float:
    """Ett tal ur miljön; tomt eller saknat ger `default`, ogiltigt är ett fel."""
    value = (environ if environ is not None else os.environ).get(name, "").strip()
    if not value:
        return default
    try:
        number = float(value)
    except ValueError as exc:
        raise SystemExit(f"{name} must be a number, got {value!r}") from exc
    if number < 0:
        raise SystemExit(f"{name} must be >= 0, got {value!r}")
    return number


# ---------------------------------------------------------------------------
# Modellen: lat laddning, ett anrop i taget, avlastning efter tomgång.


def release_memory() -> None:
    """Lämnar tillbaka frigjort minne till operativsystemet (glibc `malloc_trim`)."""
    gc.collect()
    if sys.platform.startswith("linux"):
        try:
            ctypes.CDLL("libc.so.6").malloc_trim(0)
        except (OSError, AttributeError):
            pass


class ModelSlot(Generic[T]):
    """En modell som laddas vid behov och kan släppas efter tomgång.

    `use()` håller låset under hela anropet, så att högst ett anrop i taget körs och
    modellen aldrig släpps mitt i ett anrop.
    """

    def __init__(
        self,
        loader: Callable[[], T],
        idle_unload_secs: float = 0.0,
        clock: Callable[[], float] = time.monotonic,
        release: Callable[[], None] = release_memory,
    ) -> None:
        self._loader = loader
        self.idle_unload_secs = idle_unload_secs
        self._clock = clock
        self._release = release
        self._lock = threading.Lock()
        self._model: T | None = None
        self._last_used = clock()
        self.loads = 0
        self.unloads = 0
        self.error: str | None = None
        self.initial_load_done = False

    @property
    def loaded(self) -> bool:
        return self._model is not None

    def _load_locked(self) -> T:
        if self._model is None:
            started = self._clock()
            try:
                self._model = self._loader()
            except Exception as exc:
                self.error = f"{type(exc).__name__}: {exc}"
                log("model_load_failed", error=self.error)
                raise
            # Laddningen lämnar tillfälliga kopior (t.ex. en state_dict) i glibc:s
            # arenor; utan trim ligger RSS kvar nära toppen och svg-cpu når mem_limit
            # vid första anropet.
            self._release()
            self.error = None
            self.loads += 1
            log("model_loaded", seconds=round(self._clock() - started, 1), loads=self.loads)
        return self._model

    def preload(self) -> None:
        """Laddar modellen (vid start); fel loggas och syns i `/health`."""
        try:
            with self._lock:
                self._load_locked()
                self._last_used = self._clock()
        except Exception:  # noqa: BLE001 - felet ligger i self.error
            pass
        finally:
            self.initial_load_done = True

    @contextmanager
    def use(self) -> Iterator[T]:
        """Modellen för ett anrop (laddas vid behov). Håller låset under anropet."""
        with self._lock:
            try:
                model = self._load_locked()
            except Exception as exc:
                raise ApiError(HTTPStatus.SERVICE_UNAVAILABLE, f"model could not be loaded: {exc}") from exc
            finally:
                self.initial_load_done = True
            try:
                yield model
            finally:
                self._last_used = self._clock()

    def unload_if_idle(self) -> bool:
        """Släpper modellen om den varit oanvänd i minst `idle_unload_secs` sekunder.

        Pågår ett anrop (låset upptaget) görs ingenting.
        """
        if self.idle_unload_secs <= 0 or not self._lock.acquire(blocking=False):
            return False
        try:
            if self._model is None or self._clock() - self._last_used < self.idle_unload_secs:
                return False
            self._model = None
            self.unloads += 1
        finally:
            self._lock.release()
        self._release()
        log("model_unloaded", idle_secs=self.idle_unload_secs, unloads=self.unloads)
        return True

    def start_reaper(self) -> threading.Thread | None:
        """Bakgrundstråd som anropar `unload_if_idle` (bara om avlastning är på)."""
        if self.idle_unload_secs <= 0:
            return None
        interval = max(1.0, min(30.0, self.idle_unload_secs / 4))

        def loop() -> None:
            while True:
                time.sleep(interval)
                self.unload_if_idle()

        thread = threading.Thread(target=loop, name="idle-unload", daemon=True)
        thread.start()
        return thread


# ---------------------------------------------------------------------------
# Begäran och svar.


@dataclass
class ChatRequest:
    """Det ur en chat.completions-begäran som servrarna använder."""

    model: str | None
    text: str
    image: bytes
    temperature: float = 0.0
    top_p: float = 1.0
    max_tokens: int | None = None
    stop: list[str] = field(default_factory=list)
    include_stop_str_in_output: bool = False
    skip_special_tokens: bool = True
    mm_processor_kwargs: dict[str, Any] = field(default_factory=dict)


def decode_data_url(url: str) -> bytes:
    """Byten i en `data:<mime>;base64,<data>`-URL (andra URL:er hämtas aldrig)."""
    if not url.startswith("data:"):
        raise ApiError(HTTPStatus.BAD_REQUEST, "only data: URLs are supported for images")
    header, sep, payload = url.partition(",")
    if not sep or ";base64" not in header:
        raise ApiError(HTTPStatus.BAD_REQUEST, "image data URL must be base64 encoded")
    try:
        return base64.b64decode(payload, validate=False)
    except (binascii.Error, ValueError) as exc:
        raise ApiError(HTTPStatus.BAD_REQUEST, f"invalid base64 image: {exc}") from exc


def _number(body: dict[str, Any], key: str, default: float) -> float:
    value = body.get(key, default)
    if value is None:
        return default
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise ApiError(HTTPStatus.BAD_REQUEST, f"{key} must be a number")
    return float(value)


def parse_chat_request(body: Any) -> ChatRequest:
    """Tolkar kroppen: all text i meddelandena (i ordning) och exakt en bild."""
    if not isinstance(body, dict):
        raise ApiError(HTTPStatus.BAD_REQUEST, "request body must be a JSON object")
    if body.get("stream"):
        raise ApiError(HTTPStatus.BAD_REQUEST, "stream=true is not supported")
    messages = body.get("messages")
    if not isinstance(messages, list) or not messages:
        raise ApiError(HTTPStatus.BAD_REQUEST, "messages must be a non-empty list")
    texts: list[str] = []
    images: list[bytes] = []
    for message in messages:
        content = message.get("content") if isinstance(message, dict) else None
        parts = [{"type": "text", "text": content}] if isinstance(content, str) else content
        if not isinstance(parts, list):
            raise ApiError(HTTPStatus.BAD_REQUEST, "message content must be a string or a list")
        for part in parts:
            kind = part.get("type") if isinstance(part, dict) else None
            if kind == "text":
                texts.append(str(part.get("text", "")))
            elif kind == "image_url":
                image_url = part.get("image_url")
                url = image_url.get("url") if isinstance(image_url, dict) else image_url
                if not isinstance(url, str):
                    raise ApiError(HTTPStatus.BAD_REQUEST, "image_url.url must be a string")
                images.append(decode_data_url(url))
            else:
                raise ApiError(HTTPStatus.BAD_REQUEST, f"unsupported content part {kind!r}")
    if len(images) != 1:
        raise ApiError(HTTPStatus.BAD_REQUEST, f"exactly one image is required, got {len(images)}")
    stop = body.get("stop") or []
    if isinstance(stop, str):
        stop = [stop]
    if not isinstance(stop, list) or not all(isinstance(s, str) for s in stop):
        raise ApiError(HTTPStatus.BAD_REQUEST, "stop must be a string or a list of strings")
    max_tokens = body.get("max_tokens", body.get("max_completion_tokens"))
    if max_tokens is not None and (isinstance(max_tokens, bool) or not isinstance(max_tokens, int) or max_tokens < 1):
        raise ApiError(HTTPStatus.BAD_REQUEST, "max_tokens must be a positive integer")
    mm = body.get("mm_processor_kwargs") or {}
    if not isinstance(mm, dict):
        raise ApiError(HTTPStatus.BAD_REQUEST, "mm_processor_kwargs must be an object")
    model = body.get("model")
    return ChatRequest(
        model=model if isinstance(model, str) else None,
        text="".join(texts),
        image=images[0],
        temperature=_number(body, "temperature", 0.0),
        top_p=_number(body, "top_p", 1.0),
        max_tokens=max_tokens,
        stop=[s for s in stop if s],
        include_stop_str_in_output=bool(body.get("include_stop_str_in_output", False)),
        skip_special_tokens=bool(body.get("skip_special_tokens", True)),
        mm_processor_kwargs=mm,
    )


def apply_stop(text: str, stop: list[str], include: bool) -> tuple[str, bool]:
    """Kapar texten vid första stoppsträngen (som vLLM). Ger (text, stoppad)."""
    best: tuple[int, str] | None = None
    for s in stop:
        i = text.find(s)
        if i >= 0 and (best is None or i < best[0]):
            best = (i, s)
    if best is None:
        return text, False
    i, s = best
    return (text[: i + len(s)] if include else text[:i]), True


@dataclass
class Completion:
    """Resultatet av ett anrop till modellen."""

    content: str
    prompt_tokens: int
    completion_tokens: int
    finish_reason: str


def completion_response(served_model: str, c: Completion) -> dict[str, Any]:
    """Ett `chat.completion`-svar som vLLM:s."""
    return {
        "id": f"chatcmpl-{uuid.uuid4().hex}",
        "object": "chat.completion",
        "created": int(time.time()),
        "model": served_model,
        "choices": [
            {
                "index": 0,
                "message": {"role": "assistant", "content": c.content},
                "finish_reason": c.finish_reason,
            }
        ],
        "usage": {
            "prompt_tokens": c.prompt_tokens,
            "completion_tokens": c.completion_tokens,
            "total_tokens": c.prompt_tokens + c.completion_tokens,
        },
    }


# ---------------------------------------------------------------------------
# HTTP.


class Backend(Protocol):
    """En modellserver: namn, modellplats och själva anropet."""

    served_model: str
    slot: ModelSlot[Any]

    def complete(self, model: Any, req: ChatRequest) -> Completion: ...


def check_bearer(header: str | None, api_key: str | None) -> bool:
    """`Authorization: Bearer <nyckel>` (jämförs i konstant tid). Utan nyckel: alltid ok."""
    if not api_key:
        return True
    if not header or not header.startswith("Bearer "):
        return False
    return hmac.compare_digest(header[len("Bearer ") :].encode(), api_key.encode())


def make_handler(backend: Backend, api_key: str | None = None) -> type[BaseHTTPRequestHandler]:
    """Request-hanteraren för `backend`."""

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"
        server_version = "docmirror-cpu-server"

        def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
            pass  # egen JSON-loggning

        def _send(self, status: int, payload: dict[str, Any]) -> None:
            data = json.dumps(payload, ensure_ascii=False).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def _error(self, status: int, message: str) -> None:
            kind = "invalid_request_error" if status < 500 else "server_error"
            self._send(status, {"error": {"message": message, "type": kind, "code": status}, "object": "error"})

        def _authorized(self) -> bool:
            if check_bearer(self.headers.get("Authorization"), api_key):
                return True
            self._error(HTTPStatus.UNAUTHORIZED, "missing or invalid API key")
            return False

        def do_GET(self) -> None:  # noqa: N802
            path = self.path.split("?", 1)[0]
            if path in ("/health", "/healthz"):
                slot = backend.slot
                if slot.error and not slot.loaded:
                    self._error(HTTPStatus.INTERNAL_SERVER_ERROR, f"model load failed: {slot.error}")
                elif not slot.initial_load_done:
                    self._error(HTTPStatus.SERVICE_UNAVAILABLE, "model is loading")
                else:
                    self._send(HTTPStatus.OK, {"status": "ok", "model_loaded": slot.loaded})
            elif path == "/v1/models":
                if self._authorized():
                    self._send(
                        HTTPStatus.OK,
                        {
                            "object": "list",
                            "data": [{"id": backend.served_model, "object": "model", "owned_by": "docmirror"}],
                        },
                    )
            else:
                self._error(HTTPStatus.NOT_FOUND, f"no route {path}")

        def do_POST(self) -> None:  # noqa: N802
            path = self.path.split("?", 1)[0]
            length = int(self.headers.get("Content-Length") or 0)
            if length > MAX_BODY_BYTES:
                self.close_connection = True
                self._error(HTTPStatus.REQUEST_ENTITY_TOO_LARGE, "request body too large")
                return
            raw = self.rfile.read(length) if length else b""
            if path != "/v1/chat/completions":
                self._error(HTTPStatus.NOT_FOUND, f"no route {path}")
                return
            if not self._authorized():
                return
            started = time.monotonic()
            try:
                try:
                    body = json.loads(raw or b"null")
                except json.JSONDecodeError as exc:
                    raise ApiError(HTTPStatus.BAD_REQUEST, f"invalid JSON: {exc}") from exc
                req = parse_chat_request(body)
                if req.model is not None and req.model != backend.served_model:
                    raise ApiError(HTTPStatus.NOT_FOUND, f"The model `{req.model}` does not exist.")
                queued = time.monotonic()
                with backend.slot.use() as model:
                    waited = time.monotonic() - queued
                    result = backend.complete(model, req)
            except ApiError as exc:
                log("chat_error", status=int(exc.status), message=exc.message)
                self._error(exc.status, exc.message)
                return
            except Exception as exc:  # noqa: BLE001 - blir 500 till klienten
                log("chat_error", status=500, message=f"{type(exc).__name__}: {exc}")
                self._error(HTTPStatus.INTERNAL_SERVER_ERROR, f"{type(exc).__name__}: {exc}")
                return
            log(
                "chat",
                seconds=round(time.monotonic() - started, 2),
                queued_seconds=round(waited, 2),
                prompt_tokens=result.prompt_tokens,
                completion_tokens=result.completion_tokens,
                finish_reason=result.finish_reason,
                temperature=req.temperature,
                max_tokens=req.max_tokens,
            )
            self._send(HTTPStatus.OK, completion_response(backend.served_model, result))

    return Handler


def serve(backend: Backend, host: str | None = None, port: int | None = None) -> None:
    """Startar servern: förladdning i bakgrunden, tomgångsavlastning, HTTP."""
    host = host or os.environ.get("HOST", "0.0.0.0")
    port = port or int(os.environ.get("PORT", "8000"))
    api_key = os.environ.get("API_KEY") or None
    if os.environ.get("MODEL_PRELOAD", "1") != "0":
        threading.Thread(target=backend.slot.preload, name="preload", daemon=True).start()
    else:
        backend.slot.initial_load_done = True
    backend.slot.start_reaper()
    server = ThreadingHTTPServer((host, port), make_handler(backend, api_key))
    server.daemon_threads = True
    log(
        "listening",
        host=host,
        port=port,
        model=backend.served_model,
        idle_unload_secs=backend.slot.idle_unload_secs,
        api_key=bool(api_key),
    )
    server.serve_forever()
