# gdlint-rs

Rust port of gdtoolkit 4.5.0's `gdlint` linter.

## Build

```sh
cargo build --release
```

The binary is `target/release/gdlint`. It accepts the same CLI
as Python `gdlint` (`--version`, `-h`, `-v`, `-d`, multiple files/directories,
`gdlintrc` discovery upward from cwd) and prints the same diagnostics.

To fetch a prebuilt tagged release (verified against `SHA256SUMS`), with a
`cargo build --release --locked` fallback when the asset is unavailable:

```sh
./install.sh
./install.sh --version 1.0.0
```

Tagged releases are built by `.github/workflows/release.yml` on tags
matching `v*` (Linux x86_64/aarch64, macOS universal, Windows x86_64)
and publish archives plus `SHA256SUMS` as GitHub Release assets.

## Tests

Unit tests:

```sh
cargo test
```

Fetch the pinned gdtoolkit 4.5.0 reference checkout once (or set `GDTKIT_REF`):

```sh
testkit/fetch_ref.sh
```

Official gdtoolkit linter suite (tests/linter, all 267 cases) against the Rust
binary via a temporary shim:

```sh
python3 testkit/run_official_linter_tests.py --binary target/release/gdlint
```

Parser corpus checks (official valid/invalid scripts + project `.gd` files):

```sh
python3 testkit/check_parser_corpus.py --binary target/release/gdlint
```

Whole-project output comparison and timing against Python `gdlint`:

```sh
python3 testkit/compare_project.py --binary target/release/gdlint
```

## Notes

- This is a port of the linter rules, config defaults, and grammar behavior from
  gdtoolkit 4.5.0 (MIT); see `NOTICE`.
- It implements `gdlint` only, not `gdformat`, `gdparse`, or `gd2py`.
- Hidden `--json` mode is used by the official-test shim and comparison tools.
