#!/usr/bin/env python3
"""Compare official gdlint and Rust gdlint output on the same project targets.

Runs both tools from the repo root with the same paths, parses official-format
stderr/stdout problem lines (``path:line: Error: desc (name)``) into structured
tuples, compares them as multisets, reports per-file differences and timing,
and exits nonzero on any mismatch.
"""

import argparse
import os
import re
import shutil
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path

DEFAULT_PATHS = ["addons/trickle", "test", "tutorials"]
BASE_EXCLUDED = {".git", ".godot", ".venv", "__pycache__", "godot-cpp", "ue_ref", "target"}

PROBLEM_RE = re.compile(r"^(?P<file>.+?):(?P<line>\d+): Error: (?P<rest>.*)$")
SUFFIX_RE = re.compile(r"^(?P<desc>.*) \((?P<name>[a-z0-9-]+)\)$")
SUMMARY_RE = re.compile(
    r"^(?:Failure: \d+ problems? found|Success: no problems found)$"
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


def normalize_path(repo_root, raw_path):
    path = raw_path.strip()
    candidate = Path(path)
    if candidate.is_absolute():
        abs_path = candidate
    else:
        abs_path = (repo_root / path).resolve()
    try:
        return abs_path.relative_to(repo_root).as_posix()
    except ValueError:
        return os.path.normpath(str(abs_path))


def parse_output(repo_root, stdout, stderr):
    problems = []
    diagnostics = []
    for stream in (stderr, stdout):
        for raw_line in stream.splitlines():
            line = raw_line.rstrip("\r")
            if not line.strip():
                continue
            if SUMMARY_RE.match(line.strip()):
                continue
            match = PROBLEM_RE.match(line)
            if not match:
                diagnostics.append(line)
                continue
            suffix = SUFFIX_RE.match(match.group("rest"))
            if not suffix:
                diagnostics.append(line)
                continue
            problems.append(
                (
                    normalize_path(repo_root, match.group("file")),
                    int(match.group("line")),
                    suffix.group("name"),
                    suffix.group("desc"),
                )
            )
    return problems, diagnostics


def run_tool(cmd, repo_root, timeout):
    started = time.perf_counter()
    try:
        proc = subprocess.run(
            cmd,
            cwd=repo_root,
            capture_output=True,
            text=True,
            timeout=timeout,
        )
        elapsed = time.perf_counter() - started
        return proc, elapsed, None
    except subprocess.TimeoutExpired as exc:
        elapsed = time.perf_counter() - started
        return None, elapsed, f"timed out after {exc.timeout}s"
    except OSError as exc:
        elapsed = time.perf_counter() - started
        return None, elapsed, str(exc)


def collect_limited_files(repo_root, targets, excluded, limit):
    files = []
    for target in targets:
        path = (repo_root / target).resolve()
        if path.is_file():
            try:
                files.append(path.relative_to(repo_root).as_posix())
            except ValueError:
                files.append(str(path))
            continue
        if not path.is_dir():
            files.append(target)
            continue
        for dirpath, dirnames, filenames in os.walk(path):
            dirnames[:] = sorted(
                d for d in dirnames if d not in excluded and not d.startswith(".")
            )
            for filename in sorted(filenames):
                if filename.endswith(".gd"):
                    full = Path(dirpath) / filename
                    try:
                        files.append(full.relative_to(repo_root).as_posix())
                    except ValueError:
                        files.append(str(full))
                    if limit is not None and len(files) >= limit:
                        return files
    return files[:limit] if limit is not None else files


def format_problem(problem):
    file_path, line, name, description = problem
    return f"{file_path}:{line}: Error: {description} ({name})"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "paths",
        nargs="*",
        help="paths to lint (default: addons/trickle test tutorials)",
    )
    parser.add_argument(
        "--repo", default=str(repo_root_from_script()), help="repo root (default: detected)"
    )
    parser.add_argument("--binary", help="Rust gdlint binary (default: auto-detect)")
    parser.add_argument(
        "--official",
        help="official gdlint executable (default: <repo>/tools/.venv/bin/gdlint)",
    )
    parser.add_argument(
        "--limit",
        type=int,
        default=None,
        help="only compare the first N .gd files discovered under target paths",
    )
    parser.add_argument("--timeout", type=float, default=300.0, help="seconds per tool run")
    parser.add_argument(
        "--max-diff",
        type=int,
        default=100,
        help="max differing tuples to print per side (0 = unlimited)",
    )
    args = parser.parse_args()

    repo_root = Path(args.repo).expanduser().resolve()
    binary = detect_binary(repo_root, args.binary)
    if binary is None:
        print(
            "[compare] Rust gdlint binary not found (looked in "
            "target/{release,debug}/gdlint)",
            file=sys.stderr,
        )
        return 2
    if args.official:
        official = Path(args.official).expanduser().resolve()
    else:
        venv_official = repo_root / "tools" / ".venv" / "bin" / "gdlint"
        which_official = shutil.which("gdlint")
        official = venv_official if venv_official.is_file() else (Path(which_official) if which_official else venv_official)
    if not official.is_file():
        print(f"[compare] official gdlint not found: {official}", file=sys.stderr)
        return 2

    targets = list(args.paths) if args.paths else list(DEFAULT_PATHS)
    if args.limit is not None:
        if args.limit <= 0:
            print("[compare] --limit must be positive", file=sys.stderr)
            return 2
        excluded = read_excluded_directories(repo_root)
        targets = collect_limited_files(repo_root, targets, excluded, args.limit)
        if not targets:
            print("[compare] --limit found no .gd files", file=sys.stderr)
            return 2
        print(f"[compare] --limit: comparing {len(targets)} files", flush=True)
    elif args.paths:
        print(f"[compare] comparing paths: {' '.join(targets)}", flush=True)
    else:
        print(f"[compare] comparing paths: {' '.join(targets)}", flush=True)

    official_cmd = [str(official), *targets]
    rust_cmd = [str(binary), *targets]

    official_proc, official_time, official_err = run_tool(
        official_cmd, repo_root, args.timeout
    )
    rust_proc, rust_time, rust_err = run_tool(rust_cmd, repo_root, args.timeout)

    print(f"[compare] official: {official_time:.3f}s" + (f" ({official_err})" if official_err else ""))
    print(f"[compare] rust:     {rust_time:.3f}s" + (f" ({rust_err})" if rust_err else ""))

    if official_proc is None or rust_proc is None:
        print("[compare] one or both tool invocations failed to run", file=sys.stderr)
        return 2

    official_problems, official_diag = parse_output(
        repo_root, official_proc.stdout, official_proc.stderr
    )
    rust_problems, rust_diag = parse_output(
        repo_root, rust_proc.stdout, rust_proc.stderr
    )

    official_counts = Counter(official_problems)
    rust_counts = Counter(rust_problems)
    missing = official_counts - rust_counts  # official only
    extra = rust_counts - official_counts  # rust only

    print(
        f"[compare] official: {len(official_problems)} problems, exit {official_proc.returncode}"
    )
    print(
        f"[compare] rust:     {len(rust_problems)} problems, exit {rust_proc.returncode}"
    )

    per_file = {}
    for file_path, _line, _name, _description in set(official_problems) | set(rust_problems):
        per_file.setdefault(file_path, [0, 0])
    for problem in official_problems:
        per_file[problem[0]][0] += 1
    for problem in rust_problems:
        per_file[problem[0]][1] += 1
    differing_files = sorted(
        (f, counts) for f, counts in per_file.items() if counts[0] != counts[1]
    )
    if differing_files:
        print(f"[compare] files with differing counts ({len(differing_files)}):")
        for file_path, (official_count, rust_count) in differing_files:
            print(f"  {file_path}: official={official_count} rust={rust_count}")

    mismatch = bool(missing or extra)

    if missing:
        print(f"[compare] missing in Rust ({sum(missing.values())}):")
        items = sorted(missing.elements())
        shown = items if args.max_diff == 0 else items[: args.max_diff]
        for problem in shown:
            print(f"  - {format_problem(problem)}")
        if len(shown) < len(items):
            print(f"  ... {len(items) - len(shown)} more")
    if extra:
        print(f"[compare] extra in Rust ({sum(extra.values())}):")
        items = sorted(extra.elements())
        shown = items if args.max_diff == 0 else items[: args.max_diff]
        for problem in shown:
            print(f"  + {format_problem(problem)}")
        if len(shown) < len(items):
            print(f"  ... {len(items) - len(shown)} more")

    if official_proc.returncode != rust_proc.returncode:
        mismatch = True
        print(
            "[compare] exit code mismatch: "
            f"official={official_proc.returncode} rust={rust_proc.returncode}"
        )
    if official_diag or rust_diag:
        print(f"[compare] non-problem output: official={len(official_diag)} lines, rust={len(rust_diag)} lines")
        for label, diag in (("official", official_diag), ("rust", rust_diag)):
            if not diag:
                continue
            shown = diag if args.max_diff == 0 else diag[: args.max_diff]
            for line in shown:
                print(f"  [{label}] {line}")
            if len(shown) < len(diag):
                print(f"  [{label}] ... {len(diag) - len(shown)} more lines")
        if len(official_diag) != len(rust_diag):
            mismatch = True

    if mismatch:
        print("[compare] RESULT: MISMATCH")
        return 1
    print("[compare] RESULT: MATCH")
    return 0


if __name__ == "__main__":
    sys.exit(main())
