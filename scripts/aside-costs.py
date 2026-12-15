#!/usr/bin/env python3
"""Pinned vs legacy aside cost (items 1265 + 1266): totals per mode and the last N pinned asides
against what the legacy fork would have paid, from every aside-requests.jsonl under the given
folders (default ~/.nightloom). Mirrors aside_store::cost_summary. Read-only.

Usage: scripts/aside-costs.py [--last N] [folder ...]
"""
import json, os, sys
from collections import defaultdict

def main(argv):
    last = 20
    if argv[:1] == ["--last"]:
        last, argv = int(argv[1]), argv[2:]
    roots = argv or [os.path.expanduser("~/.nightloom")]
    recs = []
    for root in roots:
        for d, _, files in os.walk(root):
            if "aside-requests.jsonl" in files:
                with open(os.path.join(d, "aside-requests.jsonl")) as f:
                    for line in f:
                        try:
                            recs.append(json.loads(line))
                        except ValueError:
                            pass
    recs.sort(key=lambda r: r.get("at_ms", 0))
    modes = defaultdict(lambda: [0, 0.0, 0.0])
    for r in recs:
        m = modes[r.get("mode") or "legacy"]
        m[0] += 1
        m[1] += r.get("cost_usd") or 0.0
        m[2] += r.get("legacy_est_usd") or 0.0
    print(f"{'mode':<16}{'requests':>9}{'cost $':>10}{'legacy est $':>14}")
    for k in sorted(modes):
        n, c, e = modes[k]
        print(f"{k:<16}{n:>9}{c:>10.2f}{e:>14.2f}")
    pinned = [r for r in recs if (r.get("mode") or "legacy") != "legacy" and r.get("legacy_est_usd") is not None][-last:]
    c = sum(r.get("cost_usd") or 0.0 for r in pinned)
    e = sum(r["legacy_est_usd"] for r in pinned)
    print(f"last {len(pinned)} pinned: ${c:.2f} paid vs ${e:.2f} the legacy fork would have (saved ${e - c:.2f})")

if __name__ == "__main__":
    main(sys.argv[1:])
