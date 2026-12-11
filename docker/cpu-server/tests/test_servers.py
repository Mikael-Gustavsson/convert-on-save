"""Tester av modellservrarnas egna delar (utan att ladda någon modell)."""

from __future__ import annotations

import pytest

from openai_compat import ChatRequest

MODULES = pytest.importorskip


def request(**kw: object) -> ChatRequest:
    base: dict[str, object] = {"model": None, "text": "<doclang>", "image": b""}
    base.update(kw)
    return ChatRequest(**base)  # type: ignore[arg-type]


class Tok:
    eos_token_id = 0


def test_granite_model_selection() -> None:
    granite = MODULES("granite_server")
    assert granite.model_from_env({}) == (
        "ibm-granite/granite-docling-v2-500m",
        "5c755096c2bda47ca448794fb842f758dd959a58",
    )
    assert granite.model_from_env({"GRANITE_MODEL": "2b"})[0] == "ibm-granite/granite-docling-v2-2b"
    assert granite.model_from_env({"MODEL_ID": "x/y", "MODEL_REVISION": "abc"}) == ("x/y", "abc")
    with pytest.raises(SystemExit):
        granite.model_from_env({"GRANITE_MODEL": "7b"})
    backend = granite.GraniteBackend({"GRANITE_MODEL": "2b", "MODEL_IDLE_UNLOAD_SECS": "300"})
    assert backend.served_model == "ibm-granite/granite-docling-v2-2b"
    assert backend.slot.idle_unload_secs == 300
    assert not backend.slot.loaded, "the model is loaded lazily, not in the constructor"


def test_granite_generation_kwargs() -> None:
    granite = MODULES("granite_server")
    tok = Tok()
    gen = granite.generation_kwargs(request(max_tokens=8192, stop=["</doclang>"]), tok)
    assert gen == {"max_new_tokens": 8192, "do_sample": False, "stop_strings": ["</doclang>"], "tokenizer": tok}
    gen = granite.generation_kwargs(request(temperature=0.5, top_p=0.9), tok)
    assert gen == {"max_new_tokens": 8192, "do_sample": True, "temperature": 0.5, "top_p": 0.9}


def test_granite_finish() -> None:
    granite = MODULES("granite_server")
    req = request(stop=["</doclang>", "<|end_of_text|>"], include_stop_str_in_output=True)
    c = granite.finish("<doclang><text>Å</text></doclang>", 475, 12, 8192, req)
    assert (c.content, c.finish_reason, c.prompt_tokens, c.completion_tokens) == (
        "<doclang><text>Å</text></doclang>",
        "stop",
        475,
        12,
    )
    c = granite.finish("<doclang><text>trunc", 475, 8192, 8192, req)
    assert c.finish_reason == "length"


def test_svg_generation_overrides_and_finish_reason() -> None:
    svg = MODULES("svg_server")
    params = svg.GenerationParams(max_new_tokens=30000, temperature=0.0, top_p=1.0)
    assert svg.generate_overrides(params) == {
        "max_new_tokens": 30000,
        "no_repeat_ngram_size": 0,
        "repetition_penalty": 1.0,
        "do_sample": False,
    }
    params = svg.GenerationParams(max_new_tokens=10, temperature=0.3, top_p=1.0)
    assert svg.generate_overrides(params)["do_sample"] is True
    assert svg.generate_overrides(params)["temperature"] == 0.3
    assert svg.finish_reason(10, 10, "<svg>") == "length"
    assert svg.finish_reason(10, 10, "<svg></svg>") == "stop"
    assert svg.finish_reason(5, 10, "<svg>") == "stop"


def test_svg_backend_defaults() -> None:
    svg = MODULES("svg_server")
    backend = svg.SvgBackend({"MAX_TOKENS_CAP": "15000"})
    assert backend.served_model == "Unlimited-SVG"
    assert backend.revision == "b639846504cd82058351bd2db65da17c4a848b6c"
    assert backend.max_tokens_cap == 15000
    assert backend.slot.idle_unload_secs == 0
