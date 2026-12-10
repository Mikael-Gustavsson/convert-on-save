"""Kontroll efter patchen: konstanterna i deepseek_ocr.py (källtext och AST) och
att modulen går att importera med de nya värdena. Avbryter bygget vid avvikelse."""

import ast
import importlib.util
import re
import sys
from pathlib import Path

EXPECTED = {"BASE_SIZE": 2048, "IMAGE_SIZE": 2048, "CROP_MODE": False, "MIN_CROPS": 2, "MAX_CROPS": 6}


def main() -> int:
    spec = importlib.util.find_spec("vllm")
    path = Path(spec.origin).parent / "transformers_utils/processors/deepseek_ocr.py"
    source = path.read_text()
    errors = []
    for name in ("BASE_SIZE", "IMAGE_SIZE", "CROP_MODE"):
        lines = re.findall(rf"^{name} = .+$", source, flags=re.M)
        if lines != [f"{name} = {EXPECTED[name]}"]:
            errors.append(f"{name}: {lines}")
    found = {}
    for node in ast.parse(source).body:
        if isinstance(node, ast.Assign) and len(node.targets) == 1 and isinstance(node.targets[0], ast.Name):
            if node.targets[0].id in EXPECTED and isinstance(node.value, ast.Constant):
                found[node.targets[0].id] = node.value.value
    if found != EXPECTED:
        errors.append(f"module constants {found} != {EXPECTED}")
    try:
        import vllm.transformers_utils.processors.deepseek_ocr as m  # noqa: E402

        imported = {k: getattr(m, k) for k in EXPECTED}
        if imported != EXPECTED:
            errors.append(f"imported constants {imported} != {EXPECTED}")
        else:
            print(f"verify: import ok: {imported}")
    except Exception as e:  # import utan GPU ska fungera; annars räcker AST-kontrollen inte
        errors.append(f"import failed: {e!r}")
    if errors:
        for e in errors:
            print(f"verify: {e}", file=sys.stderr)
        return 1
    print(f"verify: {path} ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
