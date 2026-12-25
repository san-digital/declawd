#!/usr/bin/env python3
"""Pack a release folder into a tar.gz whose entries belong to root and carry the commit time."""
from __future__ import annotations

import argparse
from collections.abc import Iterable
import gzip
import io
from pathlib import Path
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]


def git_epoch() -> int:
    return int(subprocess.check_output(
        ["git", "show", "-s", "--format=%ct", "HEAD"], cwd=ROOT, text=True
    ).strip())


def write(destination: Path, epoch: int, entries: Iterable[tuple[str, int, bytes]]) -> None:
    """Write (name, mode, data) entries to a new file."""
    with destination.open("xb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=epoch) as zipped:
            with tarfile.open(fileobj=zipped, mode="w") as archive:
                for name, mode, data in entries:
                    info = tarfile.TarInfo(name)
                    info.size = len(data)
                    info.mtime = epoch
                    info.mode = mode
                    info.uid = 0
                    info.gid = 0
                    info.uname = "root"
                    info.gname = "root"
                    archive.addfile(info, io.BytesIO(data))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    # The names keep the ./ of earlier releases. The folder has no entry of its own, because GNU tar would give its mode to the folder a user unpacks into.
    write(args.output, git_epoch(), (
        (f"./{path.name}", 0o755 if path.name == "declawd" else 0o644, path.read_bytes())
        for path in sorted(args.folder.iterdir())
    ))
    print(f"wrote {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
