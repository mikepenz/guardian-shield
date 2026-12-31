#!/usr/bin/env python3
"""Makes crates/guardian-secrets/rules/betterleaks.json from the rules of one release of Betterleaks.

Usage: python3 -I scripts/rules.py

Their file is not kept here: it lists public example keys to ignore, which read as leaked ones. It is fetched by its tag
and has to have the checksum below. To take a newer release, set TAG and SHA256, and compare LICENSE with theirs.
"""
import collections, hashlib, json, re, sys, tomllib, urllib.request
from pathlib import Path

TAG = "v2.0.3"
SHA256 = "6c675adc3afd513c5a2b613d3ad6a20784a823809a2c0bc750d2c05d03c3d6de"
SOURCE = f"https://raw.githubusercontent.com/betterleaks/betterleaks/{TAG}/config/betterleaks.toml"
FOLDER = Path(__file__).resolve().parent.parent / "crates/guardian-secrets/rules"

# Told by the forms of this project, which also say when one is harmless, as an expired token is.
TOLD_HERE = {"jwt", "jwt-base64", "private-key", "generic-credential-uri", "mongodb-connection-string"}
# A rejection that stands at the start of a filter, alone or before an `||`: whenever it holds, the whole filter does.
ENTROPY = re.compile(r'^\s*entropy\(finding\["secret"\]\)\s*(<=|<)\s*([0-9.]+)\s*(?:\|\||$)')


def main():
    with urllib.request.urlopen(SOURCE, timeout=60) as answer:
        data = answer.read()
    if hashlib.sha256(data).hexdigest() != SHA256:
        sys.exit("The file is not the one of the checksum. Nothing was written.")
    config = tomllib.loads(data.decode())
    taken, left = [], collections.Counter()
    for rule in config["rules"]:
        why = ("guesses by name alone" if rule["confidence"] == "low" else
               "told by our own forms" if rule["id"] in TOLD_HERE else
               "looks at file names" if "regex" not in rule or "path" in rule else
               "needs a second find next to it" if "components" in rule and rule.get("skipReport") else
               "only a part of another rule" if rule.get("skipReport") else
               "has no keyword" if not rule.get("keywords") else None)
        if why:
            left[why] += 1
            continue
        out = {"id": rule["id"], "regex": rule["regex"], "keywords": sorted({k.lower() for k in rule["keywords"]})}
        lines = [line for line in rule.get("filter", "").splitlines() if not line.lstrip().startswith("//")]
        if found := ENTROPY.match("\n".join(lines).strip()):
            # The secret has to be above this.
            out["entropy"] = float(found[2])
        if "valueGroup" in rule:
            out["group"] = rule["valueGroup"]
        taken.append(out)
    head = {"from": f"https://github.com/betterleaks/betterleaks {TAG}, MIT, see LICENSE"}
    rules = ",\n".join(json.dumps(r, separators=(",", ":")) for r in taken)
    (FOLDER / "betterleaks.json").write_text(f'{{"from":{json.dumps(head["from"])},"rules":[\n{rules}\n]}}\n')
    print(f"{len(taken)} rules taken, {sum('entropy' in r for r in taken)} with a least entropy.")
    for why, count in left.most_common():
        print(f"{count:4} left out: {why}")


main()
