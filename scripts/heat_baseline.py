#!/usr/bin/env python3
"""Medians from a presence-daemon log on stdin.

Reads `[heat]`, `[screen-text] pass`, and `[present]` lines. Every other line
is ignored, including the human OCR sentence. Baseline heat lines (baseline=1)
are counted out of the signature medians. Rank is floor(p * (n - 1)), the
same index the present line uses: p=0.50 for the median and p=0.95 here.
"""

import math
import sys


def fields(line):
    parsed = {}
    for part in line.split():
        if "=" not in part:
            continue
        key, value = part.split("=", 1)
        parsed[key] = value
    return parsed


def rank(values, p):
    if not values:
        return 0.0
    ordered = sorted(values)
    index = math.floor(p * (len(ordered) - 1))
    return ordered[index]


def ms_text(value):
    if value == int(value):
        return str(int(value))
    return f"{value:.1f}"


def main():
    sig_any = []
    sig25 = []
    sig100 = []
    motion25 = []
    ocr_ms = []
    p50 = []
    p99 = []
    for raw in sys.stdin:
        line = raw.strip()
        if line.startswith("[heat] "):
            parsed = fields(line)
            if parsed.get("baseline") != "0":
                continue
            try:
                got_any = float(parsed["sig_any"])
                got25 = float(parsed["sig25"])
                got100 = float(parsed["sig100"])
                got_motion = float(parsed["motion25"])
            except (KeyError, ValueError):
                continue
            sig_any.append(got_any)
            sig25.append(got25)
            sig100.append(got100)
            motion25.append(got_motion)
        elif line.startswith("[screen-text] pass "):
            parsed = fields(line)
            try:
                ocr_ms.append(float(parsed["ms"]))
            except (KeyError, ValueError):
                continue
        elif line.startswith("[present] "):
            parsed = fields(line)
            try:
                p50.append(float(parsed["p50_ms"]))
                p99.append(float(parsed["p99_ms"]))
            except (KeyError, ValueError):
                continue

    rows = [
        f"heat n={len(sig_any)}",
        f"sig_any median={rank(sig_any, 0.50):.4f} p95={rank(sig_any, 0.95):.4f}",
        f"sig25 median={rank(sig25, 0.50):.4f} p95={rank(sig25, 0.95):.4f}",
        f"sig100 median={rank(sig100, 0.50):.4f} p95={rank(sig100, 0.95):.4f}",
        f"motion25 median={rank(motion25, 0.50):.4f} p95={rank(motion25, 0.95):.4f}",
        f"ocr n={len(ocr_ms)} median_ms={ms_text(rank(ocr_ms, 0.50))} p95_ms={ms_text(rank(ocr_ms, 0.95))}",
        f"present n={len(p50)} p50_ms={rank(p50, 0.50):.1f} p99_ms={rank(p99, 0.50):.1f}",
    ]
    sys.stdout.write("\n".join(rows) + "\n")


if __name__ == "__main__":
    main()
