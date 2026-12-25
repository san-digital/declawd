#!/usr/bin/env python3
"""Generate a deterministic dependency notice from cargo-about and the files in each package."""
from __future__ import annotations

import argparse
from collections import defaultdict
import hashlib
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "THIRD_PARTY_LICENSES.txt"
NOTICE_NAME = re.compile(
    r"(un)?licen[cs]e|copying|copyright|notice|authors|acknowledg", re.IGNORECASE
)


def cargo_about() -> dict:
    result = subprocess.run(
        ["cargo", "about", "generate", "--format", "json", "--locked", "--fail"],
        cwd=ROOT,
        check=False,
        capture_output=True,
        text=True,
    )
    if result.returncode:
        sys.stderr.write(result.stderr)
        raise SystemExit(result.returncode)
    return json.loads(result.stdout)


def normalise(text: str) -> str:
    text = text.replace("\r\n", "\n").replace("\r", "\n").strip()
    return "\n".join(line.rstrip() for line in text.split("\n"))


def notice_files(package: dict) -> dict[str, str]:
    """Read the licence, copyright, notice, author and acknowledgement files at the top of a package and in its src folder."""
    root = Path(package["manifest_path"]).parent
    return {
        path.relative_to(root).as_posix(): normalise(path.read_text(encoding="utf-8"))
        for path in (*root.iterdir(), *(root / "src").rglob("*"))
        if NOTICE_NAME.match(path.name) and path.suffix != ".rs" and path.is_file()
    }


def render(document: dict) -> str:
    lines = [
        "Third-party software notices",
        "============================",
        "",
        "Generated from Cargo.lock with cargo-about and the files in each package. Do not edit by hand.",
        "",
        "Package inventory",
        "-----------------",
        "",
    ]
    packages = []
    users = defaultdict(set)
    file_names = defaultdict(set)
    for entry in document["crates"]:
        package = entry["package"]
        if package["name"] == "declawd":
            continue
        link = package.get("repository") or f"https://crates.io/crates/{package['name']}"
        files = notice_files(package)
        if not files:
            authors = ", ".join(author.split(" <")[0] for author in package["authors"])
            link += f" | no licence file in the package, by {authors}" if authors else " | no licence file in the package"
        packages.append((package["name"], package["version"], entry["license"], link))
        for name, text in files.items():
            users[text].add(f"{package['name']} {package['version']}")
            file_names[text].add(name)
    for name, version, licence, link in sorted(packages, key=lambda row: (row[0], row[1])):
        lines.append(f"- {name} {version} | {licence} | {link}")

    pin = json.loads((ROOT / "native/openssl-lts.json").read_text())
    source, revision = "https://github.com/openssl/openssl", pin["source_revision"]
    lines.append(f"- OpenSSL {pin['version']} | Apache-2.0 | {source}/commit/{revision} | licence in OPENSSL-LICENSE.txt, authors in {source}/blob/{revision}/AUTHORS.md")

    titles = {}
    for licence in document["licenses"]:
        text = normalise(licence["text"])
        titles[text] = f"{licence['name']} ({licence['id']})"
        for user in licence["used_by"]:
            package = user["crate"]
            if package["name"] != "declawd":
                users[text].add(f"{package['name']} {package['version']}")
    others = {text: ", ".join(sorted(names)) for text, names in file_names.items() if text not in titles}

    def add_texts(heading: str, summary: str, texts: dict[str, str]) -> None:
        lines.extend(["", heading, "-" * len(heading), "", summary, ""])
        rows = sorted((title, hashlib.sha256(text.encode("utf-8")).hexdigest(), text) for text, title in texts.items())
        for title, digest, text in rows:
            lines.extend([
                "=" * 79,
                f"{title}, text SHA-256 {digest}",
                f"Packages: {', '.join(sorted(users[text]))}",
                "=" * 79,
                "",
                text,
                "",
            ])

    add_texts("Licence texts", "The texts cargo-about selects, or the standard SPDX text where it finds none. Each list also names the packages that ship the same text.", titles)
    add_texts(
        "Other package files",
        "The remaining licence, copyright, notice, author and acknowledgement files at the top of each package and in its src folder.",
        others,
    )
    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    rendered = render(cargo_about())
    if args.check:
        if not OUTPUT.exists() or OUTPUT.read_text(encoding="utf-8") != rendered:
            print(
                "THIRD_PARTY_LICENSES.txt is stale; run "
                "scripts/generate-third-party-licences.py",
                file=sys.stderr,
            )
            return 1
        print("third-party licence notice verified")
        return 0
    OUTPUT.write_text(rendered, encoding="utf-8")
    print(f"wrote {OUTPUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
