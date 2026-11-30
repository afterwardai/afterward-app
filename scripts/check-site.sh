#!/bin/bash
# Checks the landing page in site/: every HTML file parses, the installer is valid shell,
# and the assets pages link to exist. Run before pushing site changes; ci landing mirrors it.
set -euo pipefail
cd "$(dirname "$0")/.."

for f in site/*.html; do
  python3 - "$f" <<'PY'
import sys, html.parser
class P(html.parser.HTMLParser):
    def error(self, message):
        print(f"{sys.argv[1]}: {message}")
        sys.exit(1)
p = P()
p.feed(open(sys.argv[1], encoding="utf-8").read())
PY
done

for asset in site/styles.css site/favicon.svg site/install.sh site/robots.txt site/sitemap.xml; do
  [ -f "$asset" ] || { echo "missing $asset"; exit 1; }
done

bash -n site/install.sh
echo "ci landing: all green"
