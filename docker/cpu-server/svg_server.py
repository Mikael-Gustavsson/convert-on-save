"""Unlimited-SVG på CPU med transformers 4.46.3 bakom ett OpenAI-kompatibelt API (WP10).

Mätt recept (`docs/steg0-cpu-runners.md` §3): Unlimited-SVG:s `infer_hf.py` med
`custom_code` (`trust_remote_code`), bf16, `attn_implementation="eager"`, `base_size` och
`image_size` 2048, `crop_mode=False`. Modellkoden hårdkodar `.cuda()` och
`torch.autocast("cuda")`; `.cuda()` görs till identitet **i den här processen** (ingen
fil i något paket ändras), och autocast stängs då av med en varning.

Tar emot det som `docmirror`s `clients::svg` skickar: bild (2048×2048 PNG-data-URL, redan
förbehandlad) och texten `<image> SVG:`, `temperature`, `top_p`, `max_tokens`,
`stream: false`. `top_k` och `repetition_penalty` ignoreras (0 respektive 1 är
modellens standard). Serverat modellnamn: `Unlimited-SVG`.

Miljö: `MODEL_ID`/`MODEL_REVISION` (standard den låsta revisionen), `SERVED_MODEL_NAME`,
`DTYPE=bf16|fp32`, `THREADS`, `MAX_TOKENS_CAP` (övre gräns för `max_tokens`, standard
30000), `MODEL_IDLE_UNLOAD_SECS` (0 = aldrig), `MODEL_PRELOAD`, `API_KEY`, `HOST`, `PORT`.
"""

from __future__ import annotations

import os
import tempfile
import time
from dataclasses import dataclass
from http import HTTPStatus
from pathlib import Path
from typing import Any

from openai_compat import ApiError, ChatRequest, Completion, ModelSlot, env_float, serve

REPO = "baidu/Unlimited-SVG"
REVISION = "b639846504cd82058351bd2db65da17c4a848b6c"
PROMPT = "<image> SVG:"
#: Unlimited-SVG:s README: max_tokens 30000.
DEFAULT_MAX_TOKENS = 30000


@dataclass
class Loaded:
    """Tokenizer och modell."""

    tokenizer: Any
    model: Any


@dataclass
class GenerationParams:
    """Parametrar för ett anrop; läses av omslaget runt `model.generate`."""

    max_new_tokens: int
    temperature: float
    top_p: float
    prompt_tokens: int = 0
    completion_tokens: int = 0


def generate_overrides(params: GenerationParams) -> dict[str, Any]:
    """Argument som ersätter `infer`s egna i `generate` (som i det mätta receptet)."""
    kwargs: dict[str, Any] = {
        "max_new_tokens": params.max_new_tokens,
        "no_repeat_ngram_size": 0,
        "repetition_penalty": 1.0,
    }
    if params.temperature > 0:
        kwargs.update(do_sample=True, temperature=params.temperature, top_p=params.top_p)
    else:
        kwargs["do_sample"] = False
    return kwargs


def finish_reason(completion_tokens: int, max_new_tokens: int, content: str) -> str:
    """`length` när taket nåddes utan avslutad SVG, annars `stop`."""
    if completion_tokens >= max_new_tokens and "</svg>" not in content:
        return "length"
    return "stop"


class SvgBackend:
    """Unlimited-SVG i transformers (custom_code)."""

    def __init__(self, environ: dict[str, str]) -> None:
        self.repo = environ.get("MODEL_ID") or REPO
        self.revision = environ.get("MODEL_REVISION") or REVISION
        self.served_model = environ.get("SERVED_MODEL_NAME") or "Unlimited-SVG"
        self.dtype_name = environ.get("DTYPE", "bf16")
        if self.dtype_name not in ("bf16", "fp32"):
            raise SystemExit(f"DTYPE must be bf16 or fp32, got {self.dtype_name!r}")
        self.threads = int(environ.get("THREADS") or (os.cpu_count() or 1))
        self.max_tokens_cap = int(env_float("MAX_TOKENS_CAP", DEFAULT_MAX_TOKENS, environ))
        self.params: GenerationParams | None = None
        self.slot: ModelSlot[Loaded] = ModelSlot(self.load, env_float("MODEL_IDLE_UNLOAD_SECS", 0.0, environ))

    def load(self) -> Loaded:
        import torch
        from huggingface_hub import snapshot_download
        from safetensors import safe_open
        from safetensors.torch import load_file
        from transformers import AutoModel, AutoTokenizer

        # Modellkoden anropar .cuda() på tensorer och moduler: identitet på CPU.
        torch.Tensor.cuda = lambda self, *a, **k: self  # type: ignore[method-assign]
        torch.nn.Module.cuda = lambda self, *a, **k: self  # type: ignore[method-assign]
        torch.set_num_threads(self.threads)
        dtype = {"bf16": torch.bfloat16, "fp32": torch.float32}[self.dtype_name]
        path = Path(snapshot_download(self.repo, revision=self.revision, local_files_only=True))
        tokenizer = AutoTokenizer.from_pretrained(path, trust_remote_code=True)
        options: dict[str, Any] = {"low_cpu_mem_usage": True}
        weights = sorted(path.glob("model*.safetensors"))
        if len(weights) == 1:
            # Vikter utan metadata laddas som state_dict (som i infer_hf.py).
            with safe_open(str(weights[0]), framework="pt", device="cpu") as shard:
                if shard.metadata() is None:
                    options = {"low_cpu_mem_usage": False, "state_dict": load_file(str(weights[0]))}
        model = AutoModel.from_pretrained(
            path,
            trust_remote_code=True,
            use_safetensors=True,
            torch_dtype=dtype,
            attn_implementation="eager",
            **options,
        ).eval()
        original = model.generate

        def generate(*args: Any, **kwargs: Any) -> Any:
            params = self.params
            if params is None:
                return original(*args, **kwargs)
            kwargs.pop("temperature", None)
            kwargs.pop("streamer", None)
            kwargs.update(generate_overrides(params))
            input_ids = args[0] if args else kwargs.get("input_ids")
            out = original(*args, **kwargs)
            prompt = int(input_ids.shape[1]) if input_ids is not None else 0
            params.prompt_tokens = prompt
            params.completion_tokens = int(out.shape[1]) - prompt
            return out

        model.generate = generate
        return Loaded(tokenizer, model)

    def complete(self, loaded: Loaded, req: ChatRequest) -> Completion:
        import torch

        if PROMPT not in req.text:
            raise ApiError(HTTPStatus.BAD_REQUEST, f"prompt must contain {PROMPT!r}")
        max_new = min(req.max_tokens or DEFAULT_MAX_TOKENS, self.max_tokens_cap)
        self.params = GenerationParams(max_new, req.temperature, req.top_p)
        started = time.monotonic()
        try:
            with tempfile.TemporaryDirectory(prefix="svg-") as tmp:
                image_path = Path(tmp) / "input.png"
                image_path.write_bytes(req.image)
                with torch.inference_mode():
                    raw = loaded.model.infer(
                        loaded.tokenizer,
                        prompt=PROMPT,
                        image_file=str(image_path),
                        output_path=tmp,
                        base_size=2048,
                        image_size=2048,
                        crop_mode=False,
                        eval_mode=True,
                    )
            params = self.params
        finally:
            self.params = None
        content = raw if isinstance(raw, str) else str(raw)
        reason = finish_reason(params.completion_tokens, max_new, content)
        tokens_per_sec = params.completion_tokens / max(time.monotonic() - started, 1e-9)
        print(f'{{"event":"svg_generated","tokens":{params.completion_tokens},"tok_per_s":{tokens_per_sec:.2f}}}', flush=True)
        return Completion(content, params.prompt_tokens, params.completion_tokens, reason)


def main() -> None:
    os.environ.setdefault("HF_MODULES_CACHE", os.path.join(tempfile.gettempdir(), "hf_modules"))
    serve(SvgBackend(dict(os.environ)))


if __name__ == "__main__":
    main()
