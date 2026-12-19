#!/usr/bin/env python3
"""Lightweight consistency checks for site/docs-only changes.

Runs in CI when a push does not touch the software, so documentation and
landing-page edits still fail fast on broken links, missing assets, stale
licence placeholders, or version drift -- without a full Windows/Arch build.
No third-party dependencies.
"""

import re
import sys
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlparse

ROOT = Path(__file__).resolve().parents[2]
errors: list[str] = []


def err(message: str) -> None:
    errors.append(message)


class PageParser(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.ids: list[str] = []
        self.refs: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        values = dict(attrs)
        if values.get("id"):
            self.ids.append(values["id"])
        for key in ("href", "src", "poster"):
            if values.get(key):
                self.refs.append(values[key])


def check_landing_page() -> None:
    page = ROOT / "docs" / "index.html"
    if not page.is_file():
        err("docs/index.html is missing")
        return
    text = page.read_text(encoding="utf-8")
    parser = PageParser()
    parser.feed(text)

    duplicates = sorted({i for i in parser.ids if parser.ids.count(i) > 1})
    if duplicates:
        err(f"docs/index.html has duplicate id(s): {', '.join(duplicates)}")

    for ref in parser.refs:
        if ref.startswith("#"):
            if len(ref) > 1 and ref[1:] not in parser.ids:
                err(f"docs/index.html anchor {ref} has no matching id")
            continue
        parsed = urlparse(ref)
        if parsed.scheme or ref.startswith("//"):
            continue
        target = (page.parent / unquote(parsed.path)).resolve()
        if not target.exists():
            err(f"docs/index.html references missing file: {ref}")

    og = re.search(r'property="og:image"\s+content="([^"]+)"', text)
    if not og:
        err("docs/index.html has no og:image meta tag")
    else:
        name = Path(urlparse(og.group(1)).path).name
        if not (ROOT / "docs" / "assets" / name).is_file():
            err(f"og:image file docs/assets/{name} is missing")


def check_readme_links() -> None:
    readme = ROOT / "README.md"
    if not readme.is_file():
        err("README.md is missing")
        return
    text = readme.read_text(encoding="utf-8")
    for ref in re.findall(r"!?\[[^\]]*\]\(([^)\s]+)\)", text):
        parsed = urlparse(ref)
        if parsed.scheme or ref.startswith("#"):
            continue
        target = (ROOT / unquote(parsed.path)).resolve()
        if not target.exists():
            err(f"README.md references missing file: {ref}")


def check_licence() -> None:
    licence = ROOT / "LICENSE"
    if not licence.is_file():
        err("LICENSE is missing")
        return
    text = licence.read_text(encoding="utf-8")
    if "<year>" in text or "<copyright holders>" in text:
        err("LICENSE still contains template placeholders")


def first_match(path: Path, pattern: str) -> str | None:
    if not path.is_file():
        err(f"{path.relative_to(ROOT)} is missing")
        return None
    match = re.search(
        pattern, path.read_text(encoding="utf-8"), re.MULTILINE | re.DOTALL
    )
    return match.group(1) if match else None


def check_version_consistency() -> None:
    cargo = first_match(
        ROOT / "Cargo.toml", r'^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"'
    )
    changelog = first_match(ROOT / "CHANGELOG.md", r"^## \[([0-9][^\]]*)\]")
    pkgbuild = first_match(ROOT / "packaging/arch/PKGBUILD", r"^pkgver=(\S+)")
    versions = {"Cargo.toml": cargo, "CHANGELOG.md": changelog, "PKGBUILD": pkgbuild}
    missing = [name for name, value in versions.items() if value is None]
    if missing:
        err(f"could not read version from: {', '.join(missing)}")
    elif len(set(versions.values())) != 1:
        detail = ", ".join(f"{name}={value}" for name, value in versions.items())
        err(f"version mismatch: {detail}")


def main() -> int:
    check_landing_page()
    check_readme_links()
    check_licence()
    check_version_consistency()
    if errors:
        for message in errors:
            print(f"::error::{message}")
        print(f"check_site: {len(errors)} error(s)")
        return 1
    print("check_site: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
