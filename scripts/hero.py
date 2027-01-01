#!/usr/bin/env python3
"""Writes the banner of the README and the website: hero-light.svg and hero-dark.svg.

Both come from one description, so they cannot drift apart. The colors are those of the app (app/src/app.css), the mark is the app icon (site/icon-light.png and icon-dark.png).
Check the result at 900 px and at 360 px, for example with `rsvg-convert -w 900 site/art/hero-light.svg -o hero.png`.

Usage: python3 -I scripts/hero.py [output folder]     (default: site/art)
"""
import base64, sys
from pathlib import Path
ROOT = Path(__file__).resolve().parent.parent
OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "site" / "art"
# The real app icon, 128 px (see design/README.md), in a look for each scheme.
ICONS = {n: base64.b64encode((ROOT / "site" / f"icon-{n}.png").read_bytes()).decode() for n in ("light", "dark")}
P = {
 "light": dict(bg="#f3f2ef", card="#ffffff", line="#d9d6cf", text="#17171a", dim="#5b5a62", accent="#b14e1b", ok="#2f7d4f", warn="#b9780a", bad="#c9352e", chip="#efedea"),
 "dark":  dict(bg="#0b0b0d", card="#131316", line="#2a2a30", text="#ededf0", dim="#a3a2ac", accent="#ff9a5c", ok="#79d596", warn="#eeb550", bad="#ff8e88", chip="#1a1a1e"),
}
SANS = "-apple-system, BlinkMacSystemFont, 'Inter', 'Segoe UI', Helvetica, Arial, sans-serif"
SERIF = "'New York', 'Playfair Display', Georgia, 'Times New Roman', serif"
MONO = "ui-monospace, 'SF Mono', Menlo, Consolas, monospace"

def svg(c, name):
    tools = ["npm", "PyPI", "Cargo", "Gradle", "Homebrew", "Go", "NuGet", "+ more"]
    layout = [(40, 232, 84), (132, 232, 84), (224, 232, 92), (40, 288, 100), (148, 288, 124), (40, 344, 56), (104, 344, 84), (196, 344, 92)]
    chips = "".join(
        f'<g transform="translate({x},{y})"><rect width="{w}" height="44" rx="10" fill="{c["chip"]}" stroke="{c["line"]}"/>'
        f'<text x="{w // 2}" y="29" text-anchor="middle" font-family="{SANS}" font-size="20" font-weight="600" fill="{c["text"]}">{t}</text></g>'
        for t, (x, y, w) in zip(tools, layout))
    checks = [("Waits 7 days for new versions", c["warn"]), ("Refuses known malware", c["bad"]), ("Compares checksums", c["ok"]), ("Checks signatures", c["ok"])]
    rows = "".join(
        f'<g transform="translate(0,{i * 34})"><circle cx="8" cy="-6" r="6" fill="{col}"/><text x="26" y="0" font-family="{SANS}" font-size="20" fill="{c["text"]}">{t}</text></g>'
        for i, (t, col) in enumerate(checks))
    outs = [("Comes through", "after it was checked", c["ok"]), ("Waits", "until it is old enough", c["warn"]), ("Blocked", "malware, never approved", c["bad"])]
    pills = "".join(
        f'<g transform="translate(880,{200 + i * 66})"><rect width="280" height="52" rx="12" fill="{c["card"]}" stroke="{c["line"]}"/><rect x="0" y="0" width="8" height="52" rx="4" fill="{col}"/>'
        f'<text x="26" y="23" font-family="{SANS}" font-size="20" font-weight="650" fill="{c["text"]}">{a}</text>'
        f'<text x="26" y="43" font-family="{SANS}" font-size="18" fill="{c["dim"]}">{b}</text></g>'
        for i, (a, b, col) in enumerate(outs))
    arrow = lambda x1, y1, x2, y2: f'<path d="M{x1} {y1} L{x2} {y2}" stroke="{c["dim"]}" stroke-width="2.5" fill="none" marker-end="url(#a)"/>'
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 420" width="1200" height="420" role="img" aria-labelledby="t d">
<title id="t">Guardian Shield</title>
<desc id="d">Package downloads from npm, PyPI, Cargo, Gradle, Homebrew, Go, NuGet and more pass through Guardian Shield on your Mac. A version either comes through checked, waits until it is old enough, or is blocked as malware.</desc>
<defs><marker id="a" viewBox="0 0 10 10" refX="8" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M1 1 L9 5 L1 9" fill="none" stroke="{c["dim"]}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></marker></defs>
<rect width="1200" height="420" fill="{c["bg"]}"/>
<image x="40" y="30" width="60" height="60" href="data:image/png;base64,{ICONS[name]}"/>\n<text x="116" y="82" font-family="{SERIF}" font-size="56" font-weight="700" fill="{c["text"]}">Guardian Shield</text>
<text x="40" y="136" font-family="{SANS}" font-size="26" fill="{c["dim"]}">New package versions wait. Known malware never gets in.</text>
<text x="40" y="176" font-family="{SANS}" font-size="20" fill="{c["dim"]}">A local proxy for the package managers on your Mac.</text>
<text x="40" y="214" font-family="{MONO}" font-size="18" fill="{c["dim"]}" letter-spacing="1">YOUR TOOLS</text>
{chips}
{arrow(332, 300, 392, 300)}
<g transform="translate(404,196)"><rect width="440" height="210" rx="16" fill="{c["card"]}" stroke="{c["accent"]}" stroke-width="2.5"/>
<text x="24" y="38" font-family="{MONO}" font-size="18" fill="{c["accent"]}" letter-spacing="1">GUARDIAN SHIELD, ON THIS MAC</text>
<g transform="translate(24,84)">{rows}</g></g>
{arrow(852, 300, 872, 300)}
{pills}
</svg>
'''
for name, c in P.items():
    (OUT / f"hero-{name}.svg").write_text(svg(c, name))
