#!/usr/bin/env bash
# Fetch the pinned upstream gdtoolkit reference checkout used by testkit/.
# Usage: fetch_ref.sh [DEST]   (default: $GDTKIT_REF or ~/.cache/gdlint-rs/godot-gdscript-toolkit-4.5.0)
set -euo pipefail

GDTOOLKIT_VERSION="4.5.0"
DEST="${1:-${GDTKIT_REF:-$HOME/.cache/gdlint-rs/godot-gdscript-toolkit-4.5.0}}"

if [ -d "$DEST/tests/linter" ]; then
	echo "fetch_ref.sh: using existing gdtoolkit $GDTOOLKIT_VERSION checkout at $DEST"
	exit 0
fi

mkdir -p "$(dirname "$DEST")"
git clone --depth 1 --branch "$GDTOOLKIT_VERSION" \
	https://github.com/Scony/godot-gdscript-toolkit.git "$DEST"
