# gdlint-rs validation testkit

Stdlib-only Python 3 helpers for validating the Rust `gdlint` rewrite against
gdtoolkit 4.5.0. Run them from anywhere; they default to the repo root derived
from this script path and the read-only official checkout at
`~/.cache/gdlint-rs/godot-gdscript-toolkit-4.5.0` (override with `--ref` or
`GDTKIT_REF`). Fetch it once with `testkit/fetch_ref.sh`.

Binary detection: `--binary`, else `GDLINT_RS_BIN`, else
`target/release/gdlint`, else `target/debug/gdlint`.

## `run_official_linter_tests.py`

Runs the unmodified official `tests/linter` pytest suite against the Rust binary:

```sh
python3 testkit/run_official_linter_tests.py
python3 testkit/run_official_linter_tests.py --binary path/to/gdlint
python3 testkit/run_official_linter_tests.py --build   # cargo build if missing
```

It copies `tests/` into a temp overlay, adds the shim `gdtoolkit` package from
`testkit/shim/` (`DEFAULT_CONFIG` matches 4.5.0; `lint_code` writes the code and a
temp `gdlintrc`, invokes `<binary> --json <file>` from that temp cwd, maps JSON
`problems` to Problem objects and raises on JSON `errors`), and puts a `gdlint`
symlink to the Rust binary first in `PATH` for `test_executable.py` (also exposed
as `GDLINT_RS_BIN`). The overlay is removed on success; it is kept on failure or
with `--keep` (or `--workdir DIR`). Unrecognised option arguments (e.g. `-k`,
`-x`) are forwarded to pytest; use `--` before any non-option pytest arguments.

## `compare_project.py`

Runs official `tools/.venv/bin/gdlint` and Rust `gdlint` on the same project
targets from the repo root (default `addons/trickle test tutorials`), parses both
standard-format outputs into `(file, line, name, description)` tuples, compares
multisets, prints per-file counts, missing/extra problems, non-problem output,
and wall-clock timings. Exits nonzero on any mismatch (including exit-code,
count, or non-problem-output-length differences).

```sh
python3 testkit/compare_project.py --repo /path/to/godot-project
python3 testkit/compare_project.py --repo /path/to/godot-project --limit 50
python3 testkit/compare_project.py --repo /path/to/godot-project addons/trickle test/unit
```

`--limit N` discovers the first N `.gd` files under the targets (honouring
`excluded_directories` from the repo `gdlintrc`) and passes that explicit file
list to both tools. `--max-diff N` controls diff printing (0 = unlimited).

## `check_parser_corpus.py`

Uses `gdlint --json` and its `errors` array to check parser behaviour:

- every official `tests/valid-gd-scripts/*.gd` must have zero errors;
- every official `tests/invalid-gd-scripts/*.gd` must have at least one error;
- project `.gd` files (default: whole repo, skipping gitignored/third-party dirs
  and dirs excluded by `gdlintrc`; batches of `--batch-size` files) should have
  zero parse errors.

```sh
python3 testkit/check_parser_corpus.py
python3 testkit/check_parser_corpus.py --repo /path/to/godot-project --project-roots addons/trickle test tutorials
python3 testkit/check_parser_corpus.py --skip-project
```

Exits nonzero if any corpus assumption or invocation fails.
