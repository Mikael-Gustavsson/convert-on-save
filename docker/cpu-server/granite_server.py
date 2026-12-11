"""Granite Docling V2 på CPU med transformers bakom ett OpenAI-kompatibelt API (WP10).

Tar emot exakt det som `docling-rs-serve` skickar (`docs/steg0-docling-rs.md` §5): texten
`<doclang>` och en sida som PNG-data-URL, `temperature`, `max_tokens`,
`skip_special_tokens`, `stop` (+ `include_stop_str_in_output`) och
`mm_processor_kwargs` (`fine_route`, bara 500M). Mätt recept: `docs/steg0-cpu-runners.md`
bilaga A (transformers 5.23.0, torch 2.14.0+cpu, bf16).

Miljö:
- `GRANITE_MODEL=500m|2b` väljer repo och låst revision; `--served-model-name` blir
  repo-id:t (som i `granite-vlm`), så att docling-rs väljer Granite-prompten.
- `MODEL_ID`/`MODEL_REVISION` överstyr repo och revision (tester, nya revisioner).
- `DTYPE=bf16|fp32` (standard bf16), `THREADS` (standard alla kärnor).
- `MODEL_IDLE_UNLOAD_SECS` (0 = aldrig), `MODEL_PRELOAD`, `API_KEY`, `HOST`, `PORT`
  (se `openai_compat.py`).
"""

from __future__ import annotations

import io
import os
from dataclasses import dataclass
from http import HTTPStatus
from typing import Any

from openai_compat import ApiError, ChatRequest, Completion, ModelSlot, apply_stop, env_float, serve

#: Låsta revisioner (docs/steg0-modeller.md 2.2, samma som compose.yaml).
MODELS: dict[str, tuple[str, str]] = {
    "500m": ("ibm-granite/granite-docling-v2-500m", "5c755096c2bda47ca448794fb842f758dd959a58"),
    "2b": ("ibm-granite/granite-docling-v2-2b", "1188de9c73d1944d15bbd03ea8691fffe9d1ac09"),
}

#: Standard för `max_tokens` (docling-rs skickar 8192).
DEFAULT_MAX_TOKENS = 8192


def model_from_env(environ: dict[str, str]) -> tuple[str, str]:
    """(repo, revision) ur `GRANITE_MODEL`, eller `MODEL_ID`/`MODEL_REVISION`."""
    choice = environ.get("GRANITE_MODEL", "500m") or "500m"
    if choice not in MODELS:
        raise SystemExit(f"GRANITE_MODEL must be 500m or 2b, got {choice!r}")
    repo, revision = MODELS[choice]
    return environ.get("MODEL_ID") or repo, environ.get("MODEL_REVISION") or revision


@dataclass
class Loaded:
    """Processor och modell."""

    processor: Any
    model: Any


class GraniteBackend:
    """Granite Docling V2 i transformers."""

    def __init__(self, environ: dict[str, str]) -> None:
        self.repo, self.revision = model_from_env(environ)
        self.served_model = environ.get("SERVED_MODEL_NAME") or self.repo
        self.dtype_name = environ.get("DTYPE", "bf16")
        if self.dtype_name not in ("bf16", "fp32"):
            raise SystemExit(f"DTYPE must be bf16 or fp32, got {self.dtype_name!r}")
        self.threads = int(environ.get("THREADS") or (os.cpu_count() or 1))
        self.slot: ModelSlot[Loaded] = ModelSlot(self.load, env_float("MODEL_IDLE_UNLOAD_SECS", 0.0, environ))

    def load(self) -> Loaded:
        import torch
        from transformers import AutoModelForImageTextToText, AutoProcessor

        torch.set_num_threads(self.threads)
        dtype = {"bf16": torch.bfloat16, "fp32": torch.float32}[self.dtype_name]
        processor = AutoProcessor.from_pretrained(self.repo, revision=self.revision)
        model = AutoModelForImageTextToText.from_pretrained(self.repo, revision=self.revision, dtype=dtype).eval()
        return Loaded(processor, model)

    def complete(self, loaded: Loaded, req: ChatRequest) -> Completion:
        import torch
        from PIL import Image, UnidentifiedImageError

        try:
            image = Image.open(io.BytesIO(req.image)).convert("RGB")
        except (UnidentifiedImageError, OSError) as exc:
            raise ApiError(HTTPStatus.BAD_REQUEST, f"cannot decode image: {exc}") from exc
        processor, model = loaded.processor, loaded.model
        messages = [{"role": "user", "content": [{"type": "image"}, {"type": "text", "text": req.text}]}]
        prompt = processor.apply_chat_template(messages, add_generation_prompt=True)
        try:
            inputs = processor(text=prompt, images=[image], return_tensors="pt", **req.mm_processor_kwargs)
        except TypeError as exc:
            raise ApiError(HTTPStatus.BAD_REQUEST, f"invalid mm_processor_kwargs: {exc}") from exc
        gen = generation_kwargs(req, processor.tokenizer)
        with torch.inference_mode():
            out = model.generate(**inputs, **gen)
        prompt_len = int(inputs["input_ids"].shape[1])
        new = out[0, prompt_len:].tolist()
        eos = processor.tokenizer.eos_token_id
        # vLLM tar inte med EOS-token i texten.
        if new and eos is not None and new[-1] == eos:
            text_ids = new[:-1]
        else:
            text_ids = new
        content = processor.decode(text_ids, skip_special_tokens=req.skip_special_tokens)
        return finish(content, prompt_len, len(new), gen["max_new_tokens"], req)


def generation_kwargs(req: ChatRequest, tokenizer: Any) -> dict[str, Any]:
    """Argument till `generate`: girig avkodning vid temperatur 0 (som docling-rs skickar)."""
    gen: dict[str, Any] = {"max_new_tokens": req.max_tokens or DEFAULT_MAX_TOKENS}
    if req.temperature > 0:
        gen.update(do_sample=True, temperature=req.temperature, top_p=req.top_p)
    else:
        gen["do_sample"] = False
    if req.stop:
        gen.update(stop_strings=req.stop, tokenizer=tokenizer)
    return gen


def finish(content: str, prompt_tokens: int, generated: int, max_new_tokens: int, req: ChatRequest) -> Completion:
    """Stoppsträngar och `finish_reason` som i vLLM."""
    content, stopped = apply_stop(content, req.stop, req.include_stop_str_in_output)
    reason = "length" if not stopped and generated >= max_new_tokens else "stop"
    return Completion(content=content, prompt_tokens=prompt_tokens, completion_tokens=generated, finish_reason=reason)


def main() -> None:
    serve(GraniteBackend(dict(os.environ)))


if __name__ == "__main__":
    main()
