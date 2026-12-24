#!/usr/bin/env python3
"""Count book-verify lines on stdin.

A line counts when it is `[locate] verify book=1 result=` plus one of
agree, next_line, missing, or ocr_failed. Every other line is ignored.
"""

import sys

PREFIX = "[locate] verify book=1 result="
NAMES = ("agree", "next_line", "missing", "ocr_failed")


def main():
    counts = {name: 0 for name in NAMES}
    for raw in sys.stdin:
        line = raw.strip()
        if not line.startswith(PREFIX):
            continue
        name = line[len(PREFIX) :]
        if name not in counts:
            continue
        counts[name] += 1
    n = sum(counts[name] for name in NAMES)
    print(
        f"n={n} agree={counts['agree']} next_line={counts['next_line']} "
        f"missing={counts['missing']} ocr_failed={counts['ocr_failed']}"
    )


if __name__ == "__main__":
    main()
