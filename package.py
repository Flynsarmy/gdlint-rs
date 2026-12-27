#!/usr/bin/env python3
"""Package a built gdlint-rs binary plus NOTICE/README for a release target."""

import argparse
import shutil
import tarfile
import tempfile
import zipfile
from pathlib import Path


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--version", required=True)
    parser.add_argument("--target", required=True, help="release slug, e.g. linux-x86_64")
    parser.add_argument("--out", default="dist", type=Path)
    args = parser.parse_args()

    binary = args.binary.resolve()
    if not binary.is_file():
        raise SystemExit(f"package.py: binary not found: {binary}")
    crate_dir = Path(__file__).resolve().parent
    exe_name = "gdlint.exe" if args.target.startswith("windows-") else "gdlint"
    pkg_name = f"gdlint-rs-{args.version}-{args.target}"
    args.out.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory() as tmp:
        pkg_dir = Path(tmp) / pkg_name
        pkg_dir.mkdir()
        shutil.copy2(binary, pkg_dir / exe_name)
        (pkg_dir / exe_name).chmod(0o755)
        for name in ("README.md", "NOTICE", "LICENSE"):
            src = crate_dir / name
            if src.is_file():
                shutil.copy2(src, pkg_dir / name)

        if args.target.startswith("windows-"):
            archive = args.out / f"{pkg_name}.zip"
            with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zf:
                for path in sorted(pkg_dir.rglob("*")):
                    if path.is_file():
                        arc = str(Path(pkg_name) / path.relative_to(pkg_dir))
                        zf.write(path, arc)
        else:
            archive = args.out / f"{pkg_name}.tar.gz"
            with tarfile.open(archive, "w:gz") as tf:
                tf.add(pkg_dir, arcname=pkg_name)
    print(archive)


if __name__ == "__main__":
    main()
