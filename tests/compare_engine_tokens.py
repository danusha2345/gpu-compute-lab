"""Compare Strata Hy4 GEN logs or Basalt greedy stdout, using paired prompts.

Usage: python compare_engine_tokens.py strata reference.out actual.out --requests 13
Exit 0 = identical ID streams, 1 = divergent output, 2 = invalid/incomplete log.
Strata logs contain input lengths only. Use the same input script on both sides.
"""
from argparse import ArgumentParser
from pathlib import Path
import re
import sys


def fields(text, pattern, count):
    rows = re.findall(pattern, text, re.MULTILINE)
    if len(rows) != count:
        raise ValueError(f"{pattern}: expected {count} records, got {len(rows)}")
    return rows


def parse(path, engine, count, length):
    text = Path(path).read_text(encoding="utf-8-sig", errors="replace")
    if engine == "basalt":
        if count != 1:
            raise ValueError("one Basalt invocation per file")
        prompt = fields(text, r"^prompt[ \t]*:[ \t]*([0-9 ]+)$", 1)[0].split()
        tokens = fields(text, r"^output[ \t]*:[ \t]*([0-9 ]+)$", 1)[0].split()
        decoded = fields(text, r"^decode[ \t]+(\d+) tokens in ", 1)[0]
        if not prompt or int(decoded) != length or len(tokens) != length:
            raise ValueError(f"{path}: incomplete Basalt output")
        return [(tuple(map(int, prompt)), list(map(int, tokens)))]
    rows = [s for s in text.splitlines() if s.startswith(("INPUT ", "IDS ", "RESULT ", "ERR "))]
    if len(rows) != count*3:
        raise ValueError(f"{path}: expected {count} complete Strata requests")
    result = []
    for i in range(count):
        inp, ids, done = rows[i*3:i*3+3]
        a = re.fullmatch(r"INPUT (\d+) (\d+)", inp)
        b = re.fullmatch(r"IDS (\d+(?:,\d+)*)", ids)
        c = re.fullmatch(r"RESULT (\d+) \d+(?:\.\d+)? DONE (\d+) (\d+) \d+(?:\.\d+)? \d+(?:\.\d+)? length(?: .*)?", done)
        if not (a and b and c) or int(a[1]) != i or int(a[2]) <= 0 or a[2] != c[3]:
            raise ValueError(f"{path}: malformed or incomplete request {i+1}")
        tokens = list(map(int, b[1].split(",")))
        if not (len(tokens) == int(c[1]) == int(c[2]) == length):
            raise ValueError(f"{path}: incomplete ID stream {i+1}")
        result.append((int(a[2]), tokens))
    return result


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("engine", choices=["strata", "basalt"])
    parser.add_argument("reference")
    parser.add_argument("actual")
    parser.add_argument("--requests", type=int, default=1)
    parser.add_argument("--length", type=int, default=128)
    args = parser.parse_args()
    if min(args.requests, args.length) < 1:
        parser.error("requests and length must be positive")
    try:
        ref, run = [parse(f, args.engine, args.requests, args.length)
                    for f in (args.reference, args.actual)]
        failures = 0
        for i, ((p, x), (q, y)) in enumerate(zip(ref, run), 1):
            if p != q:
                raise ValueError(f"request {i} has mismatched inputs")
            if x != y:
                failures += 1
                j = next(k for k in range(len(x)) if x[k] != y[k])
                print(f"DIFF request={i} position={j+1} expected={x[j]} actual={y[j]}")
        print(f"exact={args.requests-failures}/{args.requests} length={args.length}")
        return int(failures != 0)
    except (OSError, ValueError) as err:
        print(err, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())

