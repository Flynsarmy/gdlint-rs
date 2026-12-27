#!/usr/bin/env python3
"""Check Rust gdlint parser acceptance using the official parser corpora and project scripts.

Runs ``gdlint --json`` and inspects the JSON ``errors`` array:
  * official tests/valid-gd-scripts must produce no parse errors;
  * official tests/invalid-gd-scripts must produce at least one parse error each;
  * project .gd files should not produce parse errors.
"""

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

DEFAULT_REF = str(
    Path.home() / ".cache" / "gdlint-rs" / "godot-gdscript-toolkit-4.5.0"
)
BASE_EXCLUDED = {
    ".git",
    ".godot",
    ".venv",
    "__pycache__",
    "godot-cpp",
    "ue_ref",
    "target",
    "gut",
}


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


def read_excluded_directories(repo_root):
    excluded = set(BASE_EXCLUDED)
    for name in ("gdlintrc", ".gdlintrc"):
        path = repo_root / name
        if not path.is_file():
            continue
        lines = path.read_text(encoding="utf-8").splitlines()
        in_list = False
        for line in lines:
            stripped = line.strip()
            if not stripped or stripped.startswith("#"):
                continue
            if re.match(r"^excluded_directories\s*:", stripped):
                in_list = True
                continue
            if in_list:
                if line[:1] not in (" ", "\t"):
                    in_list = False
                    continue
                if stripped.startswith("- "):
                    excluded.add(stripped[2:].strip().strip("'\""))
        break
    return excluded


def discover_gd_files(repo_root, roots, excluded):
    files = []
    seen = set()
    for root in roots:
        path = Path(root)
        if not path.is_absolute():
            path = (repo_root / path).resolve()
        if path.is_file():
            candidates = [path]
        elif path.is_dir():
            candidates = []
            for dirpath, dirnames, filenames in os.walk(path):
                dirnames[:] = sorted(
                    d
                    for d in dirnames
                    if d not in excluded and not d.startswith(".")
                )
                for filename in sorted(filenames):
                    if filename.endswith(".gd"):
                        candidates.append(Path(dirpath) / filename)
        else:
            continue
        for candidate in candidates:
            key = str(candidate.resolve())
            if key in seen:
                continue
            seen.add(key)
            try:
                files.append(candidate.resolve().relative_to(repo_root).as_posix())
            except ValueError:
                files.append(str(candidate.resolve()))
    return files


def invoke_json(binary, repo_root, paths, timeout):
    proc = subprocess.run(
        [str(binary), "--json", *paths],
        cwd=repo_root,
        capture_output=True,
        text=True,
        timeout=timeout,
    )
    try:
        data = json.loads(proc.stdout)
    except json.JSONDecodeError as exc:
        return None, (
            f"invalid JSON (exit {proc.returncode}): {exc}; "
            f"stdout={proc.stdout[:200]!r} stderr={proc.stderr[:200]!r}"
        )
    if not isinstance(data, dict):
        return None, f"JSON root is {type(data).__name__}, expected object"
    return data, None


def error_entries(data):
    entries = []
    for error in data.get("errors") or []:
        if isinstance(error, dict):
            entries.append((error.get("file"), str(error.get("message", error))))
        else:
            entries.append((None, str(error)))
    return entries


def error_messages(data):
    return [
        f"{file_name}: {message}" if file_name else message
        for file_name, message in error_entries(data)
    ]


def check_valid_corpus(binary, repo_root, valid_dir, timeout, max_failures):
    files = sorted(p.name for p in valid_dir.iterdir() if p.is_file() and p.suffix == ".gd")
    failures = []
    for name in files:
        path = str(valid_dir / name)
        try:
            data, err = invoke_json(binary, repo_root, [path], timeout)
        except (OSError, subprocess.TimeoutExpired) as exc:
            failures.append((name, [str(exc)]))
            continue
        if err is not None:
            failures.append((name, [err]))
            continue
        messages = error_messages(data)
        if messages:
            failures.append((name, messages))
    print(f"Valid corpus: {len(files) - len(failures)}/{len(files)} passed, {len(failures)} failed")
    for name, messages in failures[:max_failures]:
        print(f"  FAIL {name}: {'; '.join(messages)}")
    if len(failures) > max_failures:
        print(f"  ... {len(failures) - max_failures} more failures")
    return len(failures)


def check_invalid_corpus(binary, repo_root, invalid_dir, timeout, max_failures):
    files = sorted(p.name for p in invalid_dir.iterdir() if p.is_file() and p.suffix == ".gd")
    failures = []
    for name in files:
        path = str(invalid_dir / name)
        try:
            data, err = invoke_json(binary, repo_root, [path], timeout)
        except (OSError, subprocess.TimeoutExpired) as exc:
            failures.append((name, [f"invocation failed: {exc}"]))
            continue
        if err is not None:
            failures.append((name, [err]))
            continue
        messages = error_messages(data)
        if not messages:
            failures.append((name, ["expected at least one parse error, got none"]))
    print(f"Invalid corpus: {len(files) - len(failures)}/{len(files)} passed, {len(failures)} failed")
    for name, messages in failures[:max_failures]:
        print(f"  FAIL {name}: {'; '.join(messages)}")
    if len(failures) > max_failures:
        print(f"  ... {len(failures) - max_failures} more failures")
    return len(failures)


def check_project(binary, repo_root, roots, timeout, max_failures, batch_size):
    excluded = read_excluded_directories(repo_root)
    files = discover_gd_files(repo_root, roots, excluded)
    errors = []
    invocation_failures = []
    for index in range(0, len(files), batch_size):
        chunk = files[index : index + batch_size]
        try:
            data, err = invoke_json(binary, repo_root, chunk, timeout)
        except (OSError, subprocess.TimeoutExpired) as exc:
            invocation_failures.append((f"batch starting {chunk[0]}", [str(exc)]))
            continue
        if err is not None:
            # Retry the chunk file by file so one bad output does not hide the rest.
            for rel in chunk:
                try:
                    single_data, single_err = invoke_json(binary, repo_root, [rel], timeout)
                except (OSError, subprocess.TimeoutExpired) as exc:
                    invocation_failures.append((rel, [str(exc)]))
                    continue
                if single_err is not None:
                    invocation_failures.append((rel, [single_err]))
                    continue
                for message in error_messages(single_data):
                    errors.append((rel, message))
            continue
        for file_name, message in error_entries(data):
            label = file_name or "<batch>"
            try:
                rel_label = Path(str(label)).resolve().relative_to(repo_root).as_posix()
            except (ValueError, OSError):
                rel_label = str(label)
            errors.append((rel_label, message))

    print(
        f"Project files: {len(files)} checked, {len(errors)} parse errors, "
        f"{len(invocation_failures)} invocation failures"
    )
    for rel, message in errors[:max_failures]:
        print(f"  ERROR {rel}: {message}")
    if len(errors) > max_failures:
        print(f"  ... {len(errors) - max_failures} more parse errors")
    for name, messages in invocation_failures[:max_failures]:
        print(f"  INVOCATION FAIL {name}: {'; '.join(messages)}")
    if len(invocation_failures) > max_failures:
        print(f"  ... {len(invocation_failures) - max_failures} more invocation failures")
    return len(errors) + len(invocation_failures)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--repo", default=str(repo_root_from_script()), help="repo root (default: detected)"
    )
    parser.add_argument("--binary", help="Rust gdlint binary (default: auto-detect)")
    parser.add_argument(
        "--ref",
        default=os.environ.get("GDTKIT_REF", DEFAULT_REF),
        help="official godot-gdscript-toolkit 4.5.0 checkout",
    )
    parser.add_argument("--valid-dir", help="override tests/valid-gd-scripts directory")
    parser.add_argument("--invalid-dir", help="override tests/invalid-gd-scripts directory")
    parser.add_argument(
        "--project-roots",
        nargs="+",
        default=["."],
        help="project roots to scan for .gd parse errors (default: whole repo)",
    )
    parser.add_argument("--timeout", type=float, default=120.0, help="seconds per invocation")
    parser.add_argument("--max-failures", type=int, default=50)
    parser.add_argument("--batch-size", type=int, default=100)
    parser.add_argument("--skip-valid", action="store_true")
    parser.add_argument("--skip-invalid", action="store_true")
    parser.add_argument("--skip-project", action="store_true")
    args = parser.parse_args()

    repo_root = Path(args.repo).expanduser().resolve()
    ref = Path(args.ref).expanduser().resolve()
    binary = detect_binary(repo_root, args.binary)
    if binary is None:
        print(
            "[parser] Rust gdlint binary not found (looked in "
            "target/{release,debug}/gdlint)",
            file=sys.stderr,
        )
        return 2

    valid_dir = Path(args.valid_dir).expanduser().resolve() if args.valid_dir else ref / "tests" / "valid-gd-scripts"
    invalid_dir = Path(args.invalid_dir).expanduser().resolve() if args.invalid_dir else ref / "tests" / "invalid-gd-scripts"

    failures = 0
    if not args.skip_valid:
        if not valid_dir.is_dir():
            print(f"[parser] valid corpus directory not found: {valid_dir}", file=sys.stderr)
            return 2
        failures += check_valid_corpus(
            binary, repo_root, valid_dir, args.timeout, args.max_failures
        )
    if not args.skip_invalid:
        if not invalid_dir.is_dir():
            print(f"[parser] invalid corpus directory not found: {invalid_dir}", file=sys.stderr)
            return 2
        failures += check_invalid_corpus(
            binary, repo_root, invalid_dir, args.timeout, args.max_failures
        )
    if not args.skip_project:
        failures += check_project(
            binary,
            repo_root,
            args.project_roots,
            args.timeout,
            args.max_failures,
            args.batch_size,
        )

    if failures:
        print(f"[parser] RESULT: {failures} failure(s)")
        return 1
    print("[parser] RESULT: ALL PASS")
    return 0


if __name__ == "__main__":
    sys.exit(main())
