#!/usr/bin/env bash
# Install the Rust gdlint binary from a tagged GitHub release, falling back to
# a local `cargo build --release --locked`. This repo releases the linter under
# tags named v<version> with per-platform archives and SHA256SUMS.
#
# Usage: install.sh [--version VER] [--dest DIR] [--repo OWNER/REPO]
#                   [--source] [--download-only] [--help]
# Defaults: version 1.0.0, dest target/release,
# repo Flynsarmy/gdlint-rs.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
VERSION="${GDLINT_RS_VERSION:-1.0.0}"
DEST="${GDLINT_RS_DEST:-$ROOT/target/release}"
REPO="${GDLINT_RS_REPO:-Flynsarmy/gdlint-rs}"
SOURCE_ONLY=0
DOWNLOAD_ONLY=0

usage() {
	sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
	case "$1" in
	--version) VERSION="$2"; shift 2 ;;
	--version=*) VERSION="${1#*=}"; shift ;;
	--dest) DEST="$2"; shift 2 ;;
	--dest=*) DEST="${1#*=}"; shift ;;
	--repo) REPO="$2"; shift 2 ;;
	--repo=*) REPO="${1#*=}"; shift ;;
	--source) SOURCE_ONLY=1; shift ;;
	--download-only) DOWNLOAD_ONLY=1; shift ;;
	-h | --help) usage; exit 0 ;;
	*) echo "install.sh: unknown argument: $1" >&2; usage >&2; exit 2 ;;
	esac
done

detect_target() {
	local os arch
	os="$(uname -s)"
	arch="$(uname -m)"
	case "$os" in
	Linux)
		case "$arch" in
		x86_64 | amd64) echo "linux-x86_64" ;;
		aarch64 | arm64) echo "linux-aarch64" ;;
		*) return 1 ;;
		esac
		;;
	Darwin) echo "macos-universal" ;;
	MINGW* | MSYS* | CYGWIN* | Windows_NT) echo "windows-x86_64" ;;
	*) return 1 ;;
	esac
}

build_from_source() {
	local cargo_bin="${CARGO:-}"
	if [ -z "$cargo_bin" ]; then
		if command -v cargo >/dev/null 2>&1; then
			cargo_bin="cargo"
		elif [ -x "$HOME/.cargo/bin/cargo" ]; then
			cargo_bin="$HOME/.cargo/bin/cargo"
		fi
	fi
	if [ -z "$cargo_bin" ] || [ ! -x "$(command -v "$cargo_bin" 2>/dev/null || echo "$cargo_bin")" ]; then
		echo "install.sh: cargo not found; cannot build from source" >&2
		return 1
	fi
	local crate_dir="$ROOT"
	"$cargo_bin" build --release --locked --manifest-path "$crate_dir/Cargo.toml"
	local built="$crate_dir/target/release/gdlint"
	[ -x "$built" ] || built="$built.exe"
	[ -f "$built" ] || {
		echo "install.sh: build produced no binary at $built" >&2
		return 1
	}
	mkdir -p "$DEST"
	local base
	base="$(basename "$built")"
	if [ "$(cd "$(dirname "$built")" && pwd)/$base" != "$(cd "$DEST" && pwd)/$base" ]; then
		cp "$built" "$DEST/$base"
		chmod +x "$DEST/$base"
	fi
	echo "install.sh: installed $DEST/$base (built from source)"
}

if [ "$SOURCE_ONLY" -eq 1 ]; then
	build_from_source
	exit 0
fi

SLUG="${GDLINT_RS_TARGET:-}"
if [ -z "$SLUG" ]; then
	if ! SLUG="$(detect_target)"; then
		if [ "$DOWNLOAD_ONLY" -eq 1 ]; then
			echo "install.sh: unsupported platform $(uname -s) $(uname -m)" >&2
			exit 1
		fi
		echo "install.sh: unsupported platform $(uname -s) $(uname -m); building from source" >&2
		build_from_source
		exit 0
	fi
fi

case "$SLUG" in
windows-*) EXT="zip"; EXE="gdlint.exe" ;;
*) EXT="tar.gz"; EXE="gdlint" ;;
esac
TAG="v${VERSION}"
ASSET="gdlint-rs-${VERSION}-${SLUG}.${EXT}"
BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"

TMP="$(mktemp -d "${TMPDIR:-/tmp}/gdlint-rs-install.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT

if curl -fsSL --retry 3 -o "$TMP/$ASSET" "$BASE_URL/$ASSET" &&
	curl -fsSL --retry 3 -o "$TMP/SHA256SUMS" "$BASE_URL/SHA256SUMS"; then
	EXPECTED="$(awk -v f="$ASSET" '$2 == f { print $1 }' "$TMP/SHA256SUMS")"
	if [ -z "$EXPECTED" ]; then
		echo "install.sh: SHA256SUMS has no entry for $ASSET" >&2
		exit 1
	fi
	if command -v sha256sum >/dev/null 2>&1; then
		ACTUAL="$(sha256sum "$TMP/$ASSET" | awk '{ print $1 }')"
	else
		ACTUAL="$(shasum -a 256 "$TMP/$ASSET" | awk '{ print $1 }')"
	fi
	if [ "$ACTUAL" != "$EXPECTED" ]; then
		echo "install.sh: checksum mismatch for $ASSET (expected $EXPECTED, got $ACTUAL)" >&2
		exit 1
	fi
	mkdir -p "$TMP/extract"
	case "$EXT" in
	tar.gz) tar -xzf "$TMP/$ASSET" -C "$TMP/extract" ;;
	zip) unzip -q "$TMP/$ASSET" -d "$TMP/extract" ;;
	esac
	BIN="$(find "$TMP/extract" -type f -name "$EXE" -print -quit)"
	if [ -z "$BIN" ]; then
		echo "install.sh: $ASSET did not contain $EXE" >&2
		exit 1
	fi
	mkdir -p "$DEST"
	cp "$BIN" "$DEST/$EXE"
	chmod +x "$DEST/$EXE"
	echo "install.sh: installed $DEST/$EXE (release $TAG, $SLUG)"
	exit 0
fi

if [ "$DOWNLOAD_ONLY" -eq 1 ]; then
	echo "install.sh: release asset unavailable for $TAG/$ASSET" >&2
	exit 1
fi
echo "install.sh: release asset unavailable for $TAG/$ASSET; building from source" >&2
build_from_source
