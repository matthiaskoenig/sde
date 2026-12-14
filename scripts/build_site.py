"""Build the Zensical documentation and bundle the compiled browser example."""

import argparse
import json
import shutil
import subprocess
import tomllib
from html.parser import HTMLParser
from pathlib import Path
from string import Template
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
    site.mkdir(parents=True)
    build_docs(site / "docs")
    check_docs(site / "docs")
    shutil.copytree(ROOT / "web", site / "web")
    for source in [
        ROOT / "js/loader.mjs",
        ROOT / "js/runtime/sde.wasm",
        ROOT / "crates/core/examples/transport.rs",
        *ROOT.glob("examples/*.xml"),
    ]:
        target = site / source.relative_to(ROOT)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    landing = Template((ROOT / "templates/landing.html").read_text(encoding="utf-8"))
    (site / "index.html").write_text(
        landing.substitute(version=manifest["workspace"]["package"]["version"]), encoding="utf-8"
    )
    for page in site.rglob("*.html"):
        checker = LinkChecker(page, site)
        checker.feed(page.read_text(encoding="utf-8"))
        checker.close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="New directory for the static site")
    build(parser.parse_args().destination)
