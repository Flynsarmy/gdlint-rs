#!/usr/bin/env python3
"""Run the official gdtoolkit 4.5.0 tests/linter suite against the Rust binary.

Creates an isolated temporary overlay containing a copy of the official
tests/ tree and a shim gdtoolkit package, then runs pytest on tests/linter
with the Rust binary first on PATH and exposed to the shim via GDLINT_RS_BIN.
"""

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

DEFAULT_REF = str(
    Path.home() / ".cache" / "gdlint-rs" / "godot-gdscript-toolkit-4.5.0"
)


def repo_root_from_script():
    return Path(__file__).resolve().parents[1]


def detect_binary(repo_root, override=None):
    candidates = []
    if override:
        candidates.append(Path(override))
    env_bin = os.environ.get("GDLINT_RS_BIN")
    if env_bin:
        candidates.append(Path(env_bin))
    crate_dir = Path(__file__).resolve().parents[1]
    for root in (crate_dir, repo_root):
        candidates.append(root / "target" / "release" / "gdlint")
        candidates.append(root / "target" / "debug" / "gdlint")
    for candidate in candidates:
        candidate = candidate.expanduser()
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate.resolve()
    return None


def detect_pytest(repo_root, override=None):
    if override:
        return [override]
    venv_pytest = repo_root / "tools" / ".venv" / "bin" / "pytest"
    if venv_pytest.is_file() and os.access(venv_pytest, os.X_OK):
        return [str(venv_pytest)]
    found = shutil.which("pytest")
    if found:
        return [found]
    return [sys.executable, "-m", "pytest"]


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Any unrecognised arguments (e.g. pytest -k/-x flags) are passed to pytest.",
    )
    parser.add_argument("--binary", help="path to Rust gdlint binary")
    parser.add_argument(
        "--ref",
        default=os.environ.get("GDTKIT_REF", DEFAULT_REF),
        help="official godot-gdscript-toolkit 4.5.0 checkout",
    )
    parser.add_argument(
        "--repo", default=str(repo_root_from_script()), help="repo root (default: detected)"
    )
    parser.add_argument("--pytest", help="pytest executable to use")
    parser.add_argument(
        "--workdir", help="use this explicit overlay directory instead of a temp dir"
    )
    parser.add_argument(
        "--keep", action="store_true", help="keep overlay directory (also kept on failure)"
    )
    parser.add_argument(
        "--build", action="store_true", help="run cargo build (debug) if binary is missing"
    )
    args, extra_pytest_args = parser.parse_known_args()
    if extra_pytest_args and extra_pytest_args[0] == "--":
        extra_pytest_args = extra_pytest_args[1:]

    # A leading non-option unknown argument is the optional positional binary path.
    binary_override = args.binary
    if (
        binary_override is None
        and extra_pytest_args
        and not extra_pytest_args[0].startswith("-")
    ):
        binary_override = extra_pytest_args.pop(0)

    repo_root = Path(args.repo).expanduser().resolve()
    ref = Path(args.ref).expanduser().resolve()

    binary = detect_binary(repo_root, binary_override)
    if binary is None and args.build:
        crate_dir = Path(__file__).resolve().parents[1]
        print(f"[testkit] Building Rust gdlint in {crate_dir} ...", flush=True)
        build = subprocess.run(["cargo", "build"], cwd=crate_dir)
        if build.returncode != 0:
            print("[testkit] cargo build failed", file=sys.stderr)
            return 2
        binary = detect_binary(repo_root, binary_override)
    if binary is None:
        print(
            "[testkit] Rust gdlint binary not found. Looked for "
            "target/{release,debug}/gdlint or --binary/GDLINT_RS_BIN.",
            file=sys.stderr,
        )
        return 2

    if not (ref / "tests" / "linter").is_dir():
        print(f"[testkit] Official linter tests not found under {ref}/tests/linter", file=sys.stderr)
        return 2
    shim_dir = Path(__file__).resolve().parent / "shim" / "gdtoolkit"
    if not (shim_dir / "linter" / "__init__.py").is_file():
        print(f"[testkit] Shim package missing at {shim_dir}", file=sys.stderr)
        return 2

    pytest_cmd = detect_pytest(repo_root, args.pytest)
    if args.workdir:
        workdir = Path(args.workdir).expanduser().resolve()
        if workdir.exists():
            shutil.rmtree(workdir)
    else:
        workdir = Path(tempfile.mkdtemp(prefix="gdlint_rs_official_tests_"))
    workdir.mkdir(parents=True, exist_ok=True)

    try:
        # Copy only what tests/linter needs. The official root tests/conftest.py
        # imports gdtoolkit.parser, which is intentionally not part of the shim.
        tests_dir = workdir / "tests"
        tests_dir.mkdir()
        ignore = shutil.ignore_patterns("__pycache__", ".pytest_cache", "*.pyc")
        for name in ("__init__.py", "common.py"):
            if (ref / "tests" / name).is_file():
                shutil.copy2(ref / "tests" / name, tests_dir / name)
        shutil.copytree(ref / "tests" / "linter", tests_dir / "linter", ignore=ignore)
        shutil.copytree(
            ref / "tests" / "valid-gd-scripts",
            tests_dir / "valid-gd-scripts",
            ignore=ignore,
        )
        shutil.copytree(
            shim_dir,
            workdir / "gdtoolkit",
            ignore=shutil.ignore_patterns("__pycache__", "*.pyc"),
        )
        bin_dir = workdir / "bin"
        bin_dir.mkdir()
        gdlint_link = bin_dir / "gdlint"
        try:
            os.symlink(str(binary), str(gdlint_link))
        except OSError:
            shutil.copy2(binary, gdlint_link)

        env = os.environ.copy()
        env["GDLINT_RS_BIN"] = str(binary)
        env["PATH"] = str(bin_dir) + os.pathsep + env.get("PATH", "")
        env["PYTHONPATH"] = str(workdir)
        env["PYTHONDONTWRITEBYTECODE"] = "1"

        cmd = [*pytest_cmd, "tests/linter", "-q", *extra_pytest_args]
        print(f"[testkit] binary:  {binary}", flush=True)
        print(f"[testkit] overlay: {workdir}", flush=True)
        print(f"[testkit] command: {' '.join(cmd)}", flush=True)
        proc = subprocess.run(cmd, cwd=workdir, env=env, text=True, capture_output=True)
        if proc.stdout:
            print(proc.stdout, end="")
        if proc.stderr:
            print(proc.stderr, end="", file=sys.stderr)
        print(f"[testkit] pytest exit code: {proc.returncode}", flush=True)

        if args.keep or proc.returncode != 0:
            print(f"[testkit] overlay kept at: {workdir}")
        else:
            shutil.rmtree(workdir, ignore_errors=True)
        return proc.returncode
    except Exception:
        print(f"[testkit] error; overlay kept at: {workdir}", file=sys.stderr)
        raise


if __name__ == "__main__":
    sys.exit(main())
