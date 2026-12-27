"""Shim of gdtoolkit.linter backed by the Rust gdlint binary.

Provides the same DEFAULT_CONFIG values as gdtoolkit 4.5.0 and a lint_code()
that materialises the code and a gdlintrc into a temporary directory, runs
``gdlint --json <code-file>`` from that directory, and maps the JSON result to
Problem objects.
"""

import json
import os
import subprocess
import tempfile
from dataclasses import dataclass
from pathlib import Path
from types import MappingProxyType

PASCAL_CASE = r"([A-Z][a-z0-9]*)+"
SNAKE_CASE = r"[a-z][a-z0-9]*(_[a-z0-9]+)*"
PRIVATE_SNAKE_CASE = r"_?{}".format(SNAKE_CASE)
UPPER_SNAKE_CASE = r"[A-Z][A-Z0-9]*(_[A-Z0-9]+)*"
PRIVATE_UPPER_SNAKE_CASE = f"_?{UPPER_SNAKE_CASE}"

DEFAULT_CONFIG = MappingProxyType(
    {
        # check control
        "disable": [],
        # name checks
        "function-name": r"(_on_{}(_[a-z0-9]+)*|{})".format(
            PASCAL_CASE, PRIVATE_SNAKE_CASE
        ),
        "class-name": PASCAL_CASE,
        "sub-class-name": r"_?{}".format(PASCAL_CASE),
        "signal-name": SNAKE_CASE,
        "class-variable-name": PRIVATE_SNAKE_CASE,
        "class-load-variable-name": r"({}|{})".format(PASCAL_CASE, PRIVATE_SNAKE_CASE),
        "function-variable-name": SNAKE_CASE,
        "function-preload-variable-name": PASCAL_CASE,
        "function-argument-name": PRIVATE_SNAKE_CASE,
        "loop-variable-name": PRIVATE_SNAKE_CASE,
        "enum-name": PASCAL_CASE,
        "enum-element-name": UPPER_SNAKE_CASE,
        "constant-name": PRIVATE_UPPER_SNAKE_CASE,
        "load-constant-name": r"({}|{})".format(PASCAL_CASE, PRIVATE_UPPER_SNAKE_CASE),
        # basic checks
        "duplicated-load": None,
        "expression-not-assigned": None,
        "unnecessary-pass": None,
        "unused-argument": None,
        "comparison-with-itself": None,
        # class checks
        "class-definitions-order": [
            "tools",
            "classnames",
            "extends",
            "docstrings",
            "signals",
            "enums",
            "consts",
            "staticvars",
            "exports",
            "pubvars",
            "prvvars",
            "onreadypubvars",
            "onreadyprvvars",
            "others",
        ],
        # design checks
        "max-returns": 6,
        "max-public-methods": 20,
        "function-arguments-number": 10,
        # format checks
        "max-file-lines": 1000,
        "trailing-whitespace": None,
        "max-line-length": 100,
        "tab-characters": 1,
        "mixed-tabs-and-spaces": None,
        # misc
        "excluded_directories": {".git"},
        "no-elif-return": None,
        "no-else-return": None,
    }
)


@dataclass
class Problem:
    name: str
    description: str
    line: int
    column: int


class GdlintParseError(RuntimeError):
    """Raised when the Rust linter reports a parse error."""


def _yaml_scalar(value):
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (int, float)):
        return str(value)
    if isinstance(value, str):
        # JSON double-quoted strings are valid YAML scalars and escape regex
        # backslashes/quotes correctly.
        return json.dumps(value, ensure_ascii=False)
    raise TypeError(f"Unsupported config value for gdlintrc: {value!r}")


def _config_to_yaml(config):
    lines = []
    for key, value in dict(config).items():
        if isinstance(value, (set, frozenset, tuple)):
            value = list(value)
        if key == "disable" and isinstance(value, str):
            # Some official tests pass a bare string here; treat it as a
            # single-element list so the Rust config parser accepts it.
            value = [value]
        if isinstance(value, list):
            if not value:
                lines.append(f"{key}: []")
            else:
                lines.append(f"{key}:")
                for item in value:
                    lines.append(f"  - {_yaml_scalar(item)}")
        else:
            lines.append(f"{key}: {_yaml_scalar(value)}")
    return "\n".join(lines) + "\n"


def _find_binary():
    binary = os.environ.get("GDLINT_RS_BIN")
    if not binary:
        raise RuntimeError(
            "GDLINT_RS_BIN is not set; run the official tests via "
            "testkit/run_official_linter_tests.py"
        )
    binary = os.path.abspath(binary)
    if not os.path.isfile(binary):
        raise RuntimeError(f"Rust gdlint binary not found: {binary}")
    return binary


def lint_code(gdscript_code, config=DEFAULT_CONFIG):
    binary = _find_binary()
    with tempfile.TemporaryDirectory(prefix="gdlint_rs_shim_") as tmp_dir:
        tmp = Path(tmp_dir)
        code_path = tmp / "script.gd"
        code_path.write_text(gdscript_code, encoding="utf-8")
        (tmp / "gdlintrc").write_text(_config_to_yaml(config), encoding="utf-8")

        try:
            proc = subprocess.run(
                [binary, "--json", str(code_path)],
                cwd=tmp_dir,
                capture_output=True,
                text=True,
                timeout=120,
            )
        except subprocess.TimeoutExpired as exc:
            raise RuntimeError("Rust gdlint timed out in shim lint_code") from exc
        except OSError as exc:
            raise RuntimeError(f"Failed to run Rust gdlint: {exc}") from exc

        try:
            data = json.loads(proc.stdout)
        except json.JSONDecodeError as exc:
            raise RuntimeError(
                "Rust gdlint --json did not return valid JSON "
                f"(exit {proc.returncode}):\nstdout: {proc.stdout!r}\n"
                f"stderr: {proc.stderr!r}"
            ) from exc

        errors = data.get("errors") or []
        if errors:
            messages = []
            for error in errors:
                if isinstance(error, dict):
                    msg = error.get("message", str(error))
                    file_name = error.get("file")
                    if file_name:
                        messages.append(f"{Path(str(file_name)).name}: {msg}")
                    else:
                        messages.append(str(msg))
                else:
                    messages.append(str(error))
            raise GdlintParseError("; ".join(messages))

        problems = []
        for item in data.get("problems") or []:
            problems.append(
                Problem(
                    name=item["name"],
                    description=item.get("description", ""),
                    line=int(item["line"]),
                    column=int(item.get("column", 0)),
                )
            )
        return problems
