#!/usr/bin/env python3
"""Writes site/tutorials.md from site/tutorials.html, and site/llms-full.txt from index.md and tutorials.md.

Run after editing either page. site/index.md and site/llms.txt are written by hand.
"""
import re
from html.parser import HTMLParser
from pathlib import Path

SITE = Path(__file__).resolve().parent.parent / "site"
BASE = "https://www.after-ward.com/"


class Markdown(HTMLParser):
    """Turns the contents of <main> into Markdown."""

    def __init__(self):
        super().__init__()
        self.out, self.href, self.inside, self.skip, self.item = [], None, False, 0, 0

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        if tag == "main":
            self.inside = True
        if tag in ("script", "style", "svg", "figure", "nav"):
            self.skip += 1
        if not self.inside or self.skip:
            return
        if tag in ("h2", "h3"):
            self.out.append("\n\n" + "#" * int(tag[1]) + " ")
        elif tag == "p":
            self.out.append("\n\n")
        elif tag == "ol":
            self.item = 0
        elif tag == "li":
            self.item += 1
            self.out.append(f"\n{self.item}. ")
        elif tag in ("b", "strong"):
            self.out.append("**")
        elif tag in ("code", "kbd"):
            self.out.append("`")
        elif tag == "a" and not attrs.get("href", "#").startswith("#"):
            self.href = attrs["href"]
            self.out.append("[")

    def handle_endtag(self, tag):
        if tag == "main":
            self.inside = False
        if tag in ("script", "style", "svg", "figure", "nav"):
            self.skip -= 1
            return
        if not self.inside or self.skip:
            return
        if tag in ("b", "strong"):
            self.out.append("**")
        elif tag in ("code", "kbd"):
            self.out.append("`")
        elif tag == "a" and self.href:
            url = self.href if "://" in self.href else BASE + self.href
            self.out.append(f"]({url})")
            self.href = None

    def handle_data(self, data):
        if self.inside and not self.skip:
            self.out.append(re.sub(r"\s+", " ", data))


def main():
    parser = Markdown()
    parser.feed((SITE / "tutorials.html").read_text())
    body = re.sub(r"\n[ \t]+", "\n", "".join(parser.out))
    body = re.sub(r"\n{3,}", "\n\n", body).strip()
    tutorials = f"# Afterward tutorials\n\n> Short how-to guides for Afterward.\n\nPage: {BASE}tutorials.html\n\n{body}\n"
    (SITE / "tutorials.md").write_text(tutorials)
    (SITE / "llms-full.txt").write_text((SITE / "index.md").read_text() + "\n---\n\n" + tutorials)


if __name__ == "__main__":
    main()
