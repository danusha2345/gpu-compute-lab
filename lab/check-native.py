#!/usr/bin/env python3
"""Check an isolated GCL Kbuild output before its temporary tree is removed.

Checks build records and ELF metadata, not the running kernel or GPU firmware.
Does not execute commands from Kbuild records or insert any module.
"""
import argparse
import hashlib
from pathlib import Path
import re
import shlex
import subprocess
import sys

PARTS = ("bridge.o", "stage.o", "virtio.o", "edu.o", "gcl_policy.o")
FINAL = ("gcl_pci.o", "gcl_pci.mod.o")
COMMON = ".module-common.o"  # Newer Kbuild includes scripts/module-common.c.
FORBIDDEN = re.compile(r"nvkm|nvif|nouveau|nvidia|gcl_direct|nvuvminterface|nv_kern_", re.I)


def require(ok, message):
    if not ok:
        raise ValueError(message)


def clean(text, source):
    hit = FORBIDDEN.search(text)
    require(not hit, f"{source}: forbidden dependency {hit[0] if hit else ''}")


def local(root, token):
    """An object with an approved basename from another directory is not local."""
    path = root / token
    require(path.parent.resolve() == root and not path.is_symlink(),
            f"nonlocal input: {token}")
    return path.name


def record(root, name):
    path = root / ("." + name + ".cmd")
    data = path.read_text().replace("\\\n", " ")
    # A config option in a fixdep wildcard is not an imported driver.
    clean(re.sub(r"\$\(wildcard include/config/[^)]*\)", "", data), path.name)
    cmd = re.findall(r"^(?:saved)?cmd_(\S+)\s*:=\s*(.+)$", data, re.M)
    require(len(cmd) == 1 and local(root, cmd[0][0]) == name,
            f"missing or wrong build record: {path.name}")
    return cmd[0][1], data


def link(root, name, command, manifest):
    # Ignore post-link objtool/BTF commands after the linker command.
    argv = shlex.split(command.split(";", 1)[0])
    require(argv.count("-o") == 1 and "-r" in argv, f"invalid link: {command}")
    pos = argv.index("-o") + 1
    require(pos < len(argv) and local(root, argv[pos]) == name, f"wrong output: {name}")
    inputs = []
    for i, token in enumerate(argv):
        if i == pos:
            continue
        if token.startswith("@"):
            require(name == FINAL[0] and local(root, token[1:]) == "gcl_pci.mod",
                    f"unexpected response file: {token}")
            inputs.extend(manifest)
        elif token.endswith(".o"):
            inputs.append(local(root, token))
        elif token.endswith((".a", ".so", ".ko", ".lo", ".bc")) or token.startswith("-l"):
            raise ValueError(f"unexpected library: {token}")
    return tuple(inputs)


def symbols(table, name):
    clean(table, name)
    rows = [line.split() for line in table.splitlines() if re.match(r"\s*\d+:", line)]
    require(len(rows) > 1, f"missing symbols: {name}")
    if name == "gcl_pci.ko":
        files = {row[7] for row in rows if len(row) >= 8 and row[3] == "FILE"}
        expected = {"bridge.c", "stage.c", "virtio.c", "edu.c", "gcl_pci.mod.c"}
        require(expected <= files, f"missing source units: {expected - files}")
        for unit in files - expected - {"module-common.c"}:
            require(unit.startswith("policy."), f"unexpected source unit: {unit}")
    return len(rows)


def dependencies(info):
    matches = re.findall(r"\]\s+depends=([^\n]*)", info)
    require(len(matches) == 1 and re.search(r"\]\s+name=gcl_pci\s*$", info, re.M),
            "missing or invalid .modinfo")
    clean(matches[0], ".modinfo depends")
    return matches[0]


def check_records(root):
    manifest = tuple(local(root, p) for p in (root / "gcl_pci.mod").read_text().split())
    require(manifest == PARTS, f"unexpected module manifest: {manifest}")
    for name in (FINAL[0], "gcl_pci.ko"):
        cmd, _ = record(root, name)
        inputs = link(root, name, cmd, manifest)
        accepted = (PARTS,) if name == FINAL[0] else (FINAL, FINAL + (COMMON,))
        require(inputs in accepted, f"{name}: unexpected link inputs: {inputs}")
    objects = set(PARTS + inputs)
    actual = {p.name for p in root.rglob("*.o")}
    require(actual == objects, f"extra or missing objects: {actual ^ objects}")
    for obj in objects - {FINAL[0]}:
        cmd, data = record(root, obj)
        source = re.findall(r"^source_\S+\s*:=\s*(\S+)", data, re.M)
        require(len(source) == 1 and re.search(r"^deps_\S+\s*:=", data, re.M),
                f"{obj}: incomplete source dependencies")
        if obj == COMMON:
            require(source[0].endswith("scripts/module-common.c"), "wrong common source")
        else:
            expected = "gcl_policy.S" if obj == "gcl_policy.o" else obj[:-2] + ".c"
            require(local(root, source[0]) == expected, f"{obj}: wrong source {source[0]}")
    rust, _ = record(root, "gcl_policy.S")
    require("policy.rs" in rust and "--emit=dep-info=" in rust, "missing Rust build record")
    dep = (root / "policy.d").read_text().replace("\\\n", " ")
    clean(dep, "policy.d")
    rust_files = [local(root, p) for p in dep.splitlines()[0].partition(":")[2].split()]
    require("policy.rs" in rust_files and all(p.endswith((".rs", ".sm86")) and
            (root / p).is_file() for p in rust_files), "unexpected Rust input")
    for path in root.rglob("*.cmd"):
        clean(re.sub(r"\$\(wildcard include/config/[^)]*\)", "", path.read_text()), path.name)
    return objects, len(rust_files)


def audit(root):
    objects, rust_count = check_records(root)
    def elf(arg, name):
        return subprocess.check_output(["readelf", arg, str(root / name)], text=True)
    total = sum(symbols(elf("-Ws", name), name)
                for name in sorted(objects | {"gcl_pci.ko"}))
    info = subprocess.check_output(["readelf", "-p", ".modinfo", str(root / "gcl_pci.ko")],
                                   text=True)
    deps = dependencies(info)
    digest = hashlib.sha256((root / "gcl_pci.ko").read_bytes()).hexdigest()
    print(f"PASS native-link sha256={digest} objects={','.join(sorted(objects))} "
          f"rust_inputs={rust_count} symbols={total} depends={deps or '-'}")


def self_test():
    from tempfile import TemporaryDirectory
    with TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        def put(name, value=""):
            (root / name).write_text(value)
        def cmd(name, command):
            put(f".{name}.cmd", f"savedcmd_{name} := {command}\n")
        put("gcl_pci.mod", "\n".join(PARTS))
        put("policy.rs")
        put("new.rs")
        put("policy.d", "policy-raw.s: policy.rs new.rs\n")
        cmd("gcl_policy.S", "rustc --emit=dep-info=policy.d policy.rs")
        for obj in PARTS + FINAL:
            put(obj)
            source = "gcl_policy.S" if obj == "gcl_policy.o" else obj[:-2] + ".c"
            cmd(obj, f"cc -c {source}\nsource_{obj} := {source}\ndeps_{obj} := common.h")
        cmd(FINAL[0], "ld -r -o gcl_pci.o @gcl_pci.mod")
        cmd("gcl_pci.ko", "ld -r -o gcl_pci.ko gcl_pci.o gcl_pci.mod.o")
        check_records(root)
        cases = [
            ("gcl_pci.mod", "stage.o", "../other/stage.o"),
            ("gcl_pci.mod", "stage.o", "stage.o\nhelper.o"),
            (".gcl_pci.o.cmd", "@gcl_pci.mod", "@missing.mod"),
            (".gcl_pci.ko.cmd", "gcl_pci.mod.o", "gcl_pci.mod.o extra.o"),
            (".gcl_pci.ko.cmd", "gcl_pci.mod.o", "gcl_pci.mod.o bundled.a"),
            (".bridge.o.cmd", "common.h", "drivers/gpu/drm/nouveau/include/nvif/a.h"),
            (".stage.o.cmd", "common.h", "nvkm/core.h"),
            ("policy.d", "new.rs", "../external.rs"),
        ]
        for path, old, new in cases:
            original = (root / path).read_text()
            put(path, original.replace(old, new))
            try:
                check_records(root)
            except ValueError:
                pass
            else:
                raise ValueError(f"self-test accepted {new}")
            put(path, original)
        for text in ("nvif_client", "nvkm_device", "nouveau_nvif", "nvidia_uvm", "gcl_direct"):
            try:
                symbols(f"0: test\n1: {text}", "sample.o")
            except ValueError:
                continue
            raise ValueError(f"self-test accepted {text}")
        info = "[ 0] name=gcl_pci\n[ 1] depends=virtio"
        dependencies(info)
        try:
            dependencies(info + ",nvidia")
        except ValueError:
            print("PASS native-link self-test negative=14")
            return
        raise ValueError("self-test accepted NVIDIA dependency")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true")
    parser.add_argument("directory", nargs="?", type=Path)
    args = parser.parse_args()
    if args.self_test == bool(args.directory):
        parser.error("specify either --self-test or the Kbuild directory")
    try:
        if args.self_test:
            self_test()
        else:
            audit(args.directory.resolve())
    except (OSError, ValueError, IndexError, subprocess.CalledProcessError) as err:
        sys.exit(f"FAIL native-link: {err}")
