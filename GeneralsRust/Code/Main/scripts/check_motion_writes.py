"""Keep gameplay velocity assignments inside the body that owns momentum.

This source check catches direct assignments and mutable borrows, including
individual axes. The solver, snapshot fixtures and deliberately invalid test
inputs need raw access. Behaviour tests cover the setter and impulse paths.
"""
from pathlib import Path
import re
import sys

from check_rust_loc import is_test_path
from check_unsafe_contracts import strip_comments_and_literals

SOURCE = Path(__file__).resolve().parents[1] / "src"
OWNER = Path("game_logic/physical_profile.rs")
FIELD = r"\.\s*movement\s*\.\s*velocity\b"
WRITE = re.compile(
    FIELD + r"(?:\s*\.\s*[xyz]\b|\s*\[[^]]+\])?\s*(?:[+*/%-]=|=(?!=|>))"
    r"|&\s*mut\s+[^;{}\n]*?" + FIELD
)
TEST = re.compile(r"#\s*\[\s*(?:test|cfg\(\s*test\s*\))\s*\]")


def production_writes(source: str) -> list[int]:
    if not WRITE.search(source):
        return []
    code = strip_comments_and_literals(source)
    # Skip complete test items. A test module may appear before live code.
    excluded_until = 0
    tests = iter(TEST.finditer(code))
    test = next(tests, None)
    lines = []
    for write in WRITE.finditer(code):
        while test and test.start() < write.start():
            if test.start() >= excluded_until:
                depth = 0
                for pos in range(test.end(), len(code)):
                    if code[pos] == "{":
                        depth += 1
                    elif code[pos] == "}":
                        depth -= 1
                    elif code[pos] != ";" or depth:
                        continue
                    if depth == 0:
                        excluded_until = pos + 1
                        break
            test = next(tests, None)
        if write.start() >= excluded_until:
            lines.append(code.count("\n", 0, write.start()) + 1)
    return lines


def main() -> int:
    errors = []
    for path in sorted(SOURCE.rglob("*.rs")):
        relative = path.relative_to(SOURCE)
        if relative == OWNER or is_test_path(relative):
            continue
        for line in production_writes(path.read_text(encoding="utf-8")):
            errors.append(f"{relative}:{line} use set_physical_velocity or add_velocity")
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print("No direct gameplay writes to movement.velocity outside its owner")
    return 0


if __name__ == "__main__":
    sys.exit(main())
