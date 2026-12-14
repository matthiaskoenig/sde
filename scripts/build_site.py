"""Build the Zensical documentation and bundle the compiled browser example."""

import argparse
import json
import os
import shutil
import subprocess
from html import escape
from html.parser import HTMLParser
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[1]


def build_docs(destination: Path) -> None:
    """Isolate Zensical output and cache from the repository and other builds."""
    with TemporaryDirectory(dir=destination.parent) as temp:
        project = Path(temp)
        docs = project / "docs"
        shutil.copyfile(ROOT / "zensical.toml", project / "zensical.toml")
        shutil.copytree(ROOT / "overrides", project / "overrides")
        shutil.copytree(ROOT / "docs", docs)
        shutil.copytree(ROOT / "web", docs / "web")
        for source in [
            ROOT / "js/loader.mjs",
            ROOT / "js/runtime/sde.wasm",
            ROOT / "crates/core/examples/transport.rs",
            *ROOT.glob("examples/*.xml"),
        ]:
            target = docs / source.relative_to(ROOT)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
        subprocess.run(["zensical", "build", "--strict"], cwd=project, check=True)
        shutil.move(project / "site", destination)


class LinkChecker(HTMLParser):
    """Check links in published HTML, including demo assets outside Zensical."""

    def __init__(self, page: Path, site: Path) -> None:
        super().__init__()
        self.page = page
        self.site = site

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        for key, value in attrs:
            if key not in {"href", "src"} or not value:
                continue
            link = urlsplit(value)
            if link.scheme or link.netloc or not link.path:
                continue
            # Zensical uses the Pages deployment prefix on the 404 page.
            path = unquote(link.path)
            if path.startswith("/sde/"):
                path = self.site / path.removeprefix("/sde/")
            else:
                path = self.page.parent / path
            if path.is_dir():
                path /= "index.html"
            if not path.is_file():
                raise FileNotFoundError(f"{self.page} links to missing file {value}")


def check_docs(docs: Path) -> None:
    """Check that the API guides are searchable and the theme is present."""
    search = json.loads((docs / "search.json").read_text(encoding="utf-8"))
    indexed = {item["location"] for item in search["items"]}
    missing = {"python/", "javascript/", "rust/", "sbml/"} - indexed
    if missing:
        raise ValueError(f"Missing documentation in search index: {sorted(missing)}")
    home = (docs / "index.html").read_text(encoding="utf-8")
    for marker in ("images/brand/mark.svg", "stylesheets/fonts.css", "Matthias König</a>"):
        if marker not in home:
            raise ValueError(f"Missing documentation theme content: {marker}")


def build(site: Path) -> None:
    """Stage an explicit set of public files in a new directory."""
    if site.exists():
        raise FileExistsError(f"Site destination already exists: {site}")
    site.parent.mkdir(parents=True, exist_ok=True)
    build_docs(site)
    check_docs(site)
    # Keep previously published documentation links working after moving to the root.
    for target in list(site.rglob("*.html")):
        relative = target.relative_to(site)
        if relative.parts[0] == "web" or relative.name == "404.html":
            continue
        redirect = site / "docs" / relative
        redirect.parent.mkdir(parents=True, exist_ok=True)
        destination = target.parent if target.name == "index.html" else target
        url = Path(os.path.relpath(destination, redirect.parent)).as_posix()
        if target.name == "index.html":
            url += "/"
        url = escape(url, quote=True)
        redirect.write_text(
            '<!doctype html><html lang="en"><meta charset="utf-8">'
            '<meta name="viewport" content="width=device-width, initial-scale=1">'
            f'<meta http-equiv="refresh" content="0;url={url}">'
            f'<link rel="canonical" href="{url}"><title>Documentation moved</title>'
            f'<a href="{url}">Open documentation</a></html>',
            encoding="utf-8",
        )
    for page in site.rglob("*.html"):
        checker = LinkChecker(page, site)
        checker.feed(page.read_text(encoding="utf-8"))
        checker.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="New directory for the static site")
    build(parser.parse_args().destination)
