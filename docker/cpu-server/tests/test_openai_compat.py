"""Tester av den gemensamma kärnan: tolkning, stoppsträngar, modellplatsen och HTTP."""

from __future__ import annotations

import base64
import json
import threading
import urllib.error
import urllib.request
from http.server import ThreadingHTTPServer
from typing import Any

import pytest

from openai_compat import (
    ApiError,
    ChatRequest,
    Completion,
    ModelSlot,
    apply_stop,
    check_bearer,
    decode_data_url,
    make_handler,
    parse_chat_request,
)

PNG = base64.b64encode(b"\x89PNG fake").decode()


def docling_rs_body(**extra: Any) -> dict[str, Any]:
    """Det docling-rs-serve skickar per sida (docs/steg0-docling-rs.md §5)."""
    body: dict[str, Any] = {
        "model": "ibm-granite/granite-docling-v2-500m",
        "temperature": 0,
        "messages": [
            {
                "role": "user",
                "content": [
                    {"type": "text", "text": "<doclang>"},
                    {"type": "image_url", "image_url": {"url": f"data:image/png;base64,{PNG}"}},
                ],
            }
        ],
        "max_tokens": 8192,
        "skip_special_tokens": False,
        "stop": ["</doclang>", "<|end_of_text|>"],
        "include_stop_str_in_output": True,
        "mm_processor_kwargs": {"fine_route": True},
    }
    body.update(extra)
    return body


def test_parse_docling_rs_request() -> None:
    req = parse_chat_request(docling_rs_body())
    assert req.model == "ibm-granite/granite-docling-v2-500m"
    assert req.text == "<doclang>"
    assert req.image == b"\x89PNG fake"
    assert req.temperature == 0.0
    assert req.max_tokens == 8192
    assert req.stop == ["</doclang>", "<|end_of_text|>"]
    assert req.include_stop_str_in_output is True
    assert req.skip_special_tokens is False
    assert req.mm_processor_kwargs == {"fine_route": True}


def test_parse_docmirror_svg_request() -> None:
    body = {
        "model": "Unlimited-SVG",
        "messages": [
            {
                "role": "user",
                "content": [
                    {"type": "image_url", "image_url": {"url": f"data:image/png;base64,{PNG}"}},
                    {"type": "text", "text": "<image> SVG:"},
                ],
            }
        ],
        "temperature": 0.3,
        "top_p": 1,
        "max_tokens": 30000,
        "stream": False,
        "top_k": 0,
        "repetition_penalty": 1,
    }
    req = parse_chat_request(body)
    assert req.text == "<image> SVG:"
    assert req.temperature == 0.3
    assert req.top_p == 1.0
    assert req.max_tokens == 30000
    assert req.stop == []


@pytest.mark.parametrize(
    "body",
    [
        [],
        {"messages": []},
        docling_rs_body(stream=True),
        docling_rs_body(max_tokens=0),
        docling_rs_body(temperature="hot"),
        docling_rs_body(stop=[1]),
        docling_rs_body(messages=[{"role": "user", "content": "text only"}]),
        docling_rs_body(messages=[{"role": "user", "content": [{"type": "image_url", "image_url": {"url": "https://x/y.png"}}]}]),
    ],
)
def test_parse_rejects_invalid_requests(body: Any) -> None:
    with pytest.raises(ApiError) as err:
        parse_chat_request(body)
    assert err.value.status == 400


def test_decode_data_url_requires_base64() -> None:
    assert decode_data_url("data:image/png;base64,QUJD") == b"ABC"
    with pytest.raises(ApiError):
        decode_data_url("data:image/png,ABC")


def test_apply_stop_like_vllm() -> None:
    text = "<doclang><text>a</text></doclang><|end_of_text|>"
    assert apply_stop(text, ["</doclang>", "<|end_of_text|>"], True) == ("<doclang><text>a</text></doclang>", True)
    assert apply_stop(text, ["</doclang>"], False) == ("<doclang><text>a</text>", True)
    assert apply_stop("abc", ["x"], True) == ("abc", False)
    assert apply_stop("abc", [], True) == ("abc", False)


def test_bearer_check() -> None:
    assert check_bearer(None, None)
    assert check_bearer("Bearer k", "k")
    assert not check_bearer(None, "k")
    assert not check_bearer("Bearer x", "k")
    assert not check_bearer("Basic k", "k")


class FakeClock:
    def __init__(self) -> None:
        self.now = 0.0

    def __call__(self) -> float:
        return self.now


def test_model_slot_lazy_load_and_idle_unload() -> None:
    clock = FakeClock()
    loads: list[int] = []
    released: list[bool] = []

    def loader() -> str:
        loads.append(1)
        return f"model-{len(loads)}"

    slot: ModelSlot[str] = ModelSlot(loader, idle_unload_secs=60, clock=clock, release=lambda: released.append(True))
    assert not slot.loaded
    with slot.use() as m:
        assert m == "model-1"
    assert released == [True]  # efter laddningen
    clock.now = 59
    assert not slot.unload_if_idle()
    clock.now = 61
    assert slot.unload_if_idle()
    assert not slot.loaded and released == [True, True] and slot.unloads == 1
    # Laddas igen vid nästa anrop.
    with slot.use() as m:
        assert m == "model-2"
    assert slot.loads == 2


def test_model_slot_never_unloads_when_disabled_or_busy() -> None:
    clock = FakeClock()
    slot: ModelSlot[str] = ModelSlot(lambda: "m", idle_unload_secs=0, clock=clock, release=lambda: None)
    slot.preload()
    clock.now = 10_000
    assert not slot.unload_if_idle()
    assert slot.start_reaper() is None

    busy: ModelSlot[str] = ModelSlot(lambda: "m", idle_unload_secs=1, clock=clock, release=lambda: None)
    with busy.use():
        clock.now = 20_000
        assert not busy.unload_if_idle(), "must not unload during a request"
    clock.now = 20_002
    assert busy.unload_if_idle()


def test_model_slot_load_failure_is_reported() -> None:
    def broken() -> str:
        raise RuntimeError("no weights")

    slot: ModelSlot[str] = ModelSlot(broken, release=lambda: None)
    slot.preload()
    assert slot.initial_load_done and slot.error == "RuntimeError: no weights"
    with pytest.raises(ApiError) as err, slot.use():
        pass
    assert err.value.status == 503


class EchoBackend:
    """Svarar med prompten; räknar samtidiga anrop."""

    served_model = "ibm-granite/granite-docling-v2-500m"

    def __init__(self) -> None:
        self.slot: ModelSlot[str] = ModelSlot(lambda: "echo", release=lambda: None)
        self.slot.preload()
        self.active = 0
        self.max_active = 0
        self.lock = threading.Lock()

    def complete(self, model: str, req: ChatRequest) -> Completion:
        with self.lock:
            self.active += 1
            self.max_active = max(self.max_active, self.active)
        try:
            threading.Event().wait(0.05)
            return Completion(f"{model}:{req.text}", 7, 3, "stop")
        finally:
            with self.lock:
                self.active -= 1


@pytest.fixture()
def server() -> Any:
    backend = EchoBackend()
    httpd = ThreadingHTTPServer(("127.0.0.1", 0), make_handler(backend, api_key="secret"))
    httpd.daemon_threads = True
    thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    thread.start()
    yield f"http://127.0.0.1:{httpd.server_address[1]}", backend
    httpd.shutdown()


def call(url: str, body: Any = None, key: str | None = "secret") -> tuple[int, Any]:
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(url, data=data, method="POST" if data is not None else "GET")
    req.add_header("Content-Type", "application/json")
    if key:
        req.add_header("Authorization", f"Bearer {key}")
    try:
        with urllib.request.urlopen(req, timeout=10) as resp:
            return resp.status, json.load(resp)
    except urllib.error.HTTPError as err:
        return err.code, json.load(err)


def test_http_endpoints(server: Any) -> None:
    base, _ = server
    assert call(f"{base}/health", key=None) == (200, {"status": "ok", "model_loaded": True})
    status, models = call(f"{base}/v1/models")
    assert status == 200 and models["data"][0]["id"] == "ibm-granite/granite-docling-v2-500m"
    status, body = call(f"{base}/v1/chat/completions", docling_rs_body())
    assert status == 200
    assert body["object"] == "chat.completion"
    assert body["choices"][0]["message"]["content"] == "echo:<doclang>"
    assert body["choices"][0]["finish_reason"] == "stop"
    assert body["usage"] == {"prompt_tokens": 7, "completion_tokens": 3, "total_tokens": 10}


def test_http_auth_and_errors(server: Any) -> None:
    base, _ = server
    assert call(f"{base}/v1/models", key=None)[0] == 401
    assert call(f"{base}/v1/models", key="wrong")[0] == 401
    assert call(f"{base}/v1/chat/completions", docling_rs_body(), key=None)[0] == 401
    status, body = call(f"{base}/v1/chat/completions", docling_rs_body(model="other"))
    assert status == 404 and "does not exist" in body["error"]["message"]
    assert call(f"{base}/v1/chat/completions", {"messages": []})[0] == 400
    assert call(f"{base}/nope")[0] == 404


def test_http_one_request_at_a_time(server: Any) -> None:
    base, backend = server
    threads = [
        threading.Thread(target=call, args=(f"{base}/v1/chat/completions", docling_rs_body())) for _ in range(4)
    ]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert backend.max_active == 1
