#!/usr/bin/env python3
"""Generate a deterministic dependency notice from cargo-about, the files in each package and the files that Rust ships for its standard library."""
from __future__ import annotations

import argparse
from collections import defaultdict
from collections.abc import Iterable
import hashlib
import html
import json
import os
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "THIRD_PARTY_LICENSES.txt"
NOTICE_NAME = re.compile(
    r"(un)?licen[cs]e|copying|copyright|notice|authors|acknowledg", re.IGNORECASE
)
RELEASE_TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
)


def run(*command: str, **environment: str) -> str:
    result = subprocess.run(
        command,
        cwd=ROOT,
        env={**os.environ, **environment},
        check=False,
        capture_output=True,
        encoding="utf-8",
    )
    if result.returncode:
        sys.stderr.write(result.stderr)
        raise SystemExit(result.returncode)
    return result.stdout


def cargo_about() -> dict:
    return json.loads(run("cargo", "about", "generate", "--format", "json", "--locked", "--fail"))


def normalise(text: str) -> str:
    text = text.replace("\r\n", "\n").replace("\r", "\n").strip()
    return "\n".join(line.rstrip() for line in text.split("\n"))


def notice_files(root: Path, paths: Iterable[Path]) -> dict[str, str]:
    """Read the licence, copyright, notice, author and acknowledgement files among the paths."""
    return {
        path.relative_to(root).as_posix(): normalise(path.read_text(encoding="utf-8"))
        for path in paths
        if NOTICE_NAME.match(path.name) and path.suffix != ".rs" and path.is_file()
    }


def rust_toolchain() -> tuple[str, Path]:
    """Return the version and folder of the pinned toolchain once it has the source of its standard library."""
    version = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    if f"\nrelease: {version}\n" not in run("rustc", "-vV"):
        raise SystemExit(f"rustc is not the Rust {version} that rust-toolchain.toml pins")
    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    if not (sysroot / "lib/rustlib/src/rust/library").is_dir():
        raise SystemExit("the Rust standard library source is missing; run rustup component add rust-src")
    return version, sysroot


def library_packages(library: Path) -> list[dict]:
    """Return the packages in the standard library that rustup installs for the release targets, which has the backtrace feature."""
    options = ("--locked", "--manifest-path", str(library / "std/Cargo.toml"), "--features", "backtrace")
    tree = run(
        "cargo", "tree", *options, "--edges", "normal", "--prefix", "none", "--format", "{p}",
        *(f"--target={target}" for target in RELEASE_TARGETS),
        RUSTC_BOOTSTRAP="1",
    )
    metadata = run(
        "cargo", "metadata", *options, "--format-version", "1",
        *(f"--filter-platform={target}" for target in RELEASE_TARGETS),
        RUSTC_BOOTSTRAP="1",
    )
    names = {tuple(line.split()[:2]) for line in tree.splitlines()}
    return [
        package for package in json.loads(metadata)["packages"]
        if (package["name"], f"v{package['version']}") in names
    ]


def rust_library(sysroot: Path) -> tuple[list[str], dict[str, str], list[dict]]:
    """Return a row for the library, each path that Rust's notices page lists separately and compiler_builtins, with the library's licence files and its packages.

    That page, COPYRIGHT-library.html, leaves out the licence of compiler_builtins and some packages that print backtraces, so those come from the source.
    """
    source = sysroot / "lib/rustlib/src/rust"
    page = (sysroot / "share/doc/rust/COPYRIGHT-library.html").read_text(encoding="utf-8")
    page = page[page.index("<b>File/Directory:</b>"):page.index('<h2 id="out-of-tree-dependencies">')]
    rows, licences = [], set()
    for part in page.split("<b>File/Directory:</b>")[1:]:
        paths = re.findall(r"<code>(.*?)</code>", part)
        if not paths or not all((source / path).exists() for path in paths):
            raise SystemExit(f"COPYRIGHT-library.html has an entry that is not a path in the library's source: {paths}")
        paths = ", ".join("library" if path == "." else path for path in paths)
        licence = re.search(r"<b>License:</b> (.*?)</p>", part)[1]
        owners = " and ".join(re.findall(r"<b>Copyright:</b> (.*?)</p>", part))
        rows.append(html.unescape(f"- {paths} | {licence} | copyright {owners}"))
        licences.update(re.findall(r"[\w.-]+", licence))
    files = notice_files(source, (source / "library").rglob("*"))
    for name in licences - {"AND", "OR", "WITH"}:
        files[f"{name}.txt"] = normalise((sysroot / f"share/doc/rust/licenses/{name}.txt").read_text(encoding="utf-8"))
    packages = library_packages(source / "library")
    for package in packages:
        if not package["source"] and package["license"] not in (None, "MIT OR Apache-2.0"):
            path = Path(package["manifest_path"]).parent.relative_to(source).as_posix()
            rows.append(f"- {path} | {package['license']} | {package['repository']}")
    return sorted(rows), files, [package for package in packages if package["source"]]


def render(document: dict, version: str, sysroot: Path) -> str:
    users = defaultdict(set)
    file_names = defaultdict(set)

    def add_files(user: str, files: dict[str, str]) -> None:
        for name, text in files.items():
            users[text].add(user)
            file_names[text].add(name)

    def package_rows(packages: list[tuple[dict, str]]) -> list[str]:
        rows = []
        for package, licence in sorted(packages, key=lambda row: (row[0]["name"], row[0]["version"])):
            title = f"{package['name']} {package['version']}"
            link = package.get("repository") or f"https://crates.io/crates/{package['name']}"
            root = Path(package["manifest_path"]).parent
            files = notice_files(root, (*root.iterdir(), *(root / "src").rglob("*")))
            if not files:
                authors = ", ".join(author.split(" <")[0] for author in package["authors"])
                link += f" | no licence file in the package, by {authors}" if authors else " | no licence file in the package"
            add_files(title, files)
            rows.append(f"- {title} | {licence} | {link}")
        return rows

    lines = [
        "Third-party software notices",
        "============================",
        "",
        "Generated from Cargo.lock with cargo-about, the files in each package and the files that Rust ships for its standard library. Do not edit by hand.",
        "",
        "Package inventory",
        "-----------------",
        "",
    ]
    lines.extend(package_rows([
        (entry["package"], entry["license"]) for entry in document["crates"] if entry["package"]["name"] != "declawd"
    ]))

    pin = json.loads((ROOT / "native/openssl-lts.json").read_text())
    source, revision = "https://github.com/openssl/openssl", pin["source_revision"]
    lines.append(f"- OpenSSL {pin['version']} | Apache-2.0 | {source}/commit/{revision} | licence in OPENSSL-LICENSE.txt, authors in {source}/blob/{revision}/AUTHORS.md")

    parts, files, packages = rust_library(sysroot)
    add_files(f"Rust standard library {version}", files)
    lines.extend([
        "",
        "Rust standard library",
        "---------------------",
        "",
        f"Every release binary contains parts of the Rust {version} standard library. The first path is its source, in https://github.com/rust-lang/rust/tree/{version}. The others are the paths in it that Rust's COPYRIGHT-library.html lists separately, and compiler_builtins, which contains libm under the MIT licence. The packages are the ones it is built from on the four release platforms.",
        "",
        *parts,
        *package_rows([(package, package["license"].replace("/", " OR ")) for package in packages]),
    ])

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
        "The remaining licence, copyright, notice, author and acknowledgement files at the top of each package and in its src folder, and those that Rust ships for its standard library.",
        others,
    )
    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    rendered = render(cargo_about(), *rust_toolchain())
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
