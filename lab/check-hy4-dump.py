#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""Compare two Hy4-Flash SQ64 --dump --all-logits folders with ids.txt.

Requires NumPy. Exit 0 means every intermediate and logit matches numerically,
1 means numerical differences, 2 means invalid inputs. Use --csv for details.
"""
import argparse
import csv
from pathlib import Path
import tempfile

import numpy as np


def stages():
    for layer in range(42):
        if layer in (1, 11, 21, 31):
            yield f"x_L{layer}_engram"
        yield f"x_L{layer}_attn"
        yield f"x_L{layer}_mlp"
    yield "logits"


def score(name, a, b):
    if a.shape != b.shape or not a.size:
        raise ValueError(f"{name} incompatible shapes {a.shape} and {b.shape}")
    for m in (a, b):
        if m.dtype != np.float32 or not np.isfinite(m).all():
            raise ValueError(f"{name} expected finite FP32")
    diff = np.abs(a.astype(np.float64) - b)
    positions = np.flatnonzero(diff.reshape(len(a), -1).max(axis=1))
    return dict(stage=name, count=a.size, changed=np.count_nonzero(diff),
                tokens=len(positions), first_token=int(positions[0])+1 if len(positions) else "",
                mae=diff.mean(), maximum=diff.max(), rmse=np.sqrt(np.mean(diff**2)),
                top1_changed=np.count_nonzero(a.argmax(1) != b.argmax(1)) if name=="logits" else "")


def ids(folder):
    tokens = [int(x) for x in (folder / "ids.txt").read_text().split()]
    if not tokens or any(x<0 or x>=120832 for x in tokens):
        raise ValueError(f"invalid input IDs in {folder}")
    return tokens


def inspect(left, right):
    tokens = ids(left)
    if tokens != ids(right):
        raise ValueError("input IDs differ")
    for folder in (left, right):
        names = {p.stem for p in folder.glob("*.npy")}
        missing = set(stages()) - names
        if missing:
            raise ValueError(f"{folder} missing {sorted(missing)}")
    rows = []
    for name in stages():
        a, b = [np.load(folder / (name+".npy"), allow_pickle=False, mmap_mode="r")
                for folder in (left, right)]
        expected = (len(tokens),120832) if name=="logits" else (len(tokens),4,3072)
        if a.shape != expected:
            raise ValueError(f"{name} expected {expected}, got {a.shape}")
        rows.append(score(name,a,b))
    return rows


def self_test():
    def require(ok):
        if not ok:
            raise RuntimeError("self-test failed")
    x = np.eye(3,dtype=np.float32)
    y = x.copy()
    require(not score("logits",x,y)["changed"])
    y[1,2] = 2
    r = score("logits",x,y)
    require(r["changed"]==1 and r["first_token"]==2 and r["top1_changed"]==1)
    for z in (x[:2],x.astype(np.float64),x*np.nan):
        try:
            score("logits",x,z)
        except ValueError:
            continue
        raise RuntimeError("accepted invalid array")
    with tempfile.TemporaryDirectory() as name:
        d=Path(name)
        (d/"ids.txt").write_text("1")
        try:
            inspect(d,d)
        except ValueError as exc:
            require("missing" in str(exc))
        else:
            raise RuntimeError("accepted absent layers")
    print("PASS")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folders",type=Path,nargs="*")
    parser.add_argument("--csv",type=Path)
    parser.add_argument("--self-test",action="store_true")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        if not args.folders:
            return 0
    if len(args.folders)!=2:
        parser.error("provide two dump folders")
    try:
        rows = inspect(*args.folders)
        if args.csv:
            with args.csv.open("x",newline="",encoding="utf-8") as f:
                w=csv.DictWriter(f,fieldnames=rows[0])
                w.writeheader()
                w.writerows(rows)
    except (ValueError,OSError,EOFError) as exc:
        parser.error(str(exc))
    first=next((r for r in rows if r["changed"]),None)
    print("First differing stage",first)
    print("Logits",rows[-1])
    return int(first is not None)


if __name__=="__main__":
    raise SystemExit(main())

