#!/usr/bin/env python3
"""Writes the licenses of the libraries inside Memocho, for the packages.

third-party-licenses.py TARGET... OUTPUT

Each TARGET is a Rust target, such as x86_64-unknown-linux-gnu.
"""

import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
IS_LICENSE = re.compile(r"(licen[sc]e|copying|copyright|notice|unlicense|ofl)", re.I)
# Some licenses ask to say where the source is.
SOURCES = "The source code of every library is at https://crates.io/crates/NAME/VERSION.\n"


def linked_packages(targets: list[str]) -> list[dict]:
    """Everything that ends up in the program: no build or test tools."""
    command = ["cargo", "metadata", "--format-version=1", "--locked"]
    command += [f"--filter-platform={target}" for target in targets]
    output = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, check=True).stdout
    metadata = json.loads(output)
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    own = set(metadata["workspace_members"])
    pending, seen = list(own), set()
    while pending:
        package = pending.pop()
        if package in seen:
            continue
        seen.add(package)
        for dependency in nodes[package]["deps"]:
            if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
                pending.append(dependency["pkg"])
    return sorted((packages[i] for i in seen - own), key=lambda p: (p["name"], p["version"]))


def license_texts(package: dict) -> list[str]:
    folder = Path(package["manifest_path"]).parent
    files = {path for path in folder.iterdir() if path.is_file() and IS_LICENSE.match(path.name)}
    # Fonts and icons inside a library can have one of their own.
    files |= {
        path
        for path in folder.rglob("*")
        if path.is_file()
        and path.suffix in ("", ".txt", ".md")
        and re.match(r"(licen[sc]e|copying|ofl)", path.name, re.I)
        and "test" not in str(path.relative_to(folder)).lower()
    }
    texts = [path.read_text(errors="replace").strip() for path in sorted(files)]
    return [text for text in texts if len(text) > 100]


def main() -> None:
    *targets, output = sys.argv[1:]
    packages = linked_packages(targets)
    users, missing = defaultdict(list), []
    for package in packages:
        name = f"{package['name']} {package['version']}"
        texts = license_texts(package)
        for text in dict.fromkeys(texts):
            users[re.sub(r"\s+", " ", text)].append((name, text))
        if not texts:
            authors = ", ".join(package["authors"]) or f"the authors of {package['name']}"
            missing.append(f"{name}: {package['license']}. Copyright {authors}")
    # The most used go first.
    texts = sorted(users.values(), key=lambda entries: -len(entries))

    parts = ["Memocho includes these libraries.\n" + SOURCES]
    parts.append("\n".join(f"{p['name']} {p['version']}: {p['license']}" for p in packages))
    if missing:
        note = "These do not bring the text of their license, which is among the ones below:"
        parts.append("\n".join([note, "", *missing]))
    for entries in texts:
        names = ", ".join(name for name, _ in entries)
        parts.append(f"{names}\n\n{entries[0][1]}")
    Path(output).write_text(("\n\n" + "=" * 80 + "\n\n").join(parts) + "\n")
    print(f"{len(packages)} libraries, {len(texts)} texts, {len(missing)} without one")


main()
