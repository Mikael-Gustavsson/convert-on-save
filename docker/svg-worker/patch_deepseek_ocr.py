"""Processor-patchen för Unlimited-SVG (körs bara vid build av svg-worker-avbilden).

Exakt samma ersättningar som i Unlimited-SVG:s README (baidu/Unlimited-SVG@d6460dc,
avsnittet "### vLLM"; se docs/steg0-modeller.md 1.2): i
vllm/transformers_utils/processors/deepseek_ocr.py sätts BASE_SIZE = 2048,
IMAGE_SIZE = 2048 och CROP_MODE = False. Varje regex måste träffa exakt en rad,
annars avbryts bygget. Sökvägen tas fram utan att importera vLLM (find_spec) och
jämförs med README:ns sysconfig-sökväg.
"""

import importlib.util
import re
import sys
import sysconfig
from pathlib import Path

RELATIVE = "transformers_utils/processors/deepseek_ocr.py"
VALUES = {"BASE_SIZE": 2048, "IMAGE_SIZE": 2048, "CROP_MODE": False}


def main() -> int:
    spec = importlib.util.find_spec("vllm")
    if spec is None or spec.origin is None:
        print("patch: vllm is not installed", file=sys.stderr)
        return 1
    path = Path(spec.origin).parent / RELATIVE
    readme_path = Path(sysconfig.get_path("purelib")) / "vllm" / RELATIVE
    if path.resolve() != readme_path.resolve():
        print(f"patch: vllm found at {path}, README expects {readme_path}", file=sys.stderr)
        return 1
    source = path.read_text()
    for name, value in VALUES.items():
        source, count = re.subn(rf"^{name} = .+$", f"{name} = {value}", source, flags=re.M)
        if count != 1:
            raise RuntimeError(f"Cannot configure {name}: {count} matches in {path}")
    temporary = path.with_suffix(".py.tmp")
    temporary.write_text(source)
    temporary.replace(path)
    print(f"patch: {path}: " + ", ".join(f"{k} = {v}" for k, v in VALUES.items()))
    return 0


if __name__ == "__main__":
    sys.exit(main())
