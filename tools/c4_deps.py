#!/usr/bin/env python3
"""Writes the code dependencies of the LikeC4 model (docs/architecture.deps.c4), read from the code.

    python3 tools/c4_deps.py           write docs/architecture.deps.c4
    python3 tools/c4_deps.py --check   exit 1 if that file is stale, or if docs/architecture.c4 claims a code
                                       dependency the code no longer has

docs/architecture.c4 holds the elements and the relations a person has to say something about: a label, a `smell`, a
`question`, a `wire`. This script adds every other code dependency, so the model cannot drift from the code:

  - which element is which code comes from the elements' `link`: a .rs file, or a crate folder (`link ../crates/ui`);
    a `crate` element without a link is matched on its title, the package name (the Musette crates);
  - firmware/src/bin/opencc600: `mod x;` in main.rs, `crate::x` / `super::x` in the others; `opencc600_firmware::x`
    for the hardware layer; `name::` for the crates of firmware/Cargo.toml (in main.rs a `mod` of the same name wins,
    as in Rust);
  - firmware/src: `crate::x` and `super::x`, and the crates by name;
  - crates/*: the [dependencies] of their Cargo.toml.

A pair already related in docs/architecture.c4 (any kind, either label) is left out of the generated file.

Then the rules of the architecture, on the dependencies the code has; a dependency stated `smell` (red) or `question`
(amber) in docs/architecture.c4 is a known exception, so the debt can shrink but nothing new gets in unseen:

  1. no cycle between the modules of the binary;
  2. nothing depends on what is tagged #dev or #test (the test hook must be able to go), but #dev / #test elements
     themselves and the #root (main, which wires everything);
  3. the hardware layer uses only itself and the low-level crates of HAL_MAY_USE (#test elements excepted);
  4. the domain crates stay hardware independent: none of HARDWARE_PACKAGES in their [dependencies].
"""

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MODEL = ROOT / "docs" / "architecture.c4"
OUT = ROOT / "docs" / "architecture.deps.c4"
BIN = ROOT / "firmware" / "src" / "bin" / "opencc600"
LIB = ROOT / "firmware" / "src"

# relations kinds that are not code dependencies: never reported as stale
NOT_CODE = {"wire"}
# relation kinds that declare a known exception to the rules
EXCEPTION = {"smell", "question"}

BIN_LAYER = "cc600.esp32.bin"
HAL_LAYER = "cc600.esp32.hal"
DOMAIN_LAYER = "cc600.esp32.domain"
# rule 3: the packages the hardware layer may use (formats, protocols, decoders; no application logic)
HAL_MAY_USE = {"fat32", "nrf-link", "sensors", "remote", "identity", "protocol-cc600", "settings-cc600"}
# rule 4
HARDWARE_PACKAGES = re.compile(r"^(esp-|embassy-|trouble-host$|bt-hci$|esp_)")


def without_comment(line: str) -> str:
    """The line without its `//` comment (not one inside a quoted string)."""
    quoted = False
    for i, ch in enumerate(line):
        if ch == "'":
            quoted = not quoted
        elif not quoted and line.startswith("//", i):
            return line[:i]
    return line


def parse_model(text: str):
    """The elements (fqn -> (kind, title, link)), the relations ((src, dst, kind, label)) and the tags (fqn -> set) of
    the `model` block."""
    elements: dict[str, tuple[str, str, str | None]] = {}
    tags: dict[str, set[str]] = {}
    raw_relations = []  # (scope, src, dst, kind, label)
    stack: list[str | None] = []  # the open blocks: an element's name, or None
    in_model = False
    for raw in text.splitlines():
        line = without_comment(raw)
        code = re.sub(r"'[^']*'", "''", line)
        if not in_model:
            if re.match(r"^\s*model\s*\{", code):
                in_model, stack = True, [None]
            continue
        scope = ".".join(n for n in stack if n)
        name = None
        m = re.match(r"^\s*(\w+)\s*=\s*(\w+)\s+'([^']*)'", line)
        if m:
            name, kind, title = m.groups()
            elements[f"{scope}.{name}" if scope else name] = (kind, title, None)
        lm = re.match(r"^\s*link\s+(\S+)", line)
        if lm and scope:
            kind, title, _ = elements[scope]
            elements[scope] = (kind, title, lm.group(1))
        if scope and re.match(r"^\s*#\w+(\s*,?\s*#\w+)*\s*$", line):
            tags.setdefault(scope, set()).update(re.findall(r"#(\w+)", line))
        rm = re.match(r"^\s*([\w.]+)\s+-(?:\[(\w+)\]-)?>\s+([\w.]+)\s*(?:'([^']*)')?\s*$", line)
        if rm:
            src, kind, dst, label = rm.groups()
            raw_relations.append((scope, src, dst, kind, label))
        for ch in code:
            if ch == "{":
                stack.append(name)
                name = None
            elif ch == "}":
                stack.pop()
                if not stack:
                    in_model = False
    relations = [(resolve(elements, sc, s), resolve(elements, sc, d), k, l) for sc, s, d, k, l in raw_relations]
    return elements, relations, tags


def resolve(elements, scope: str, ref: str) -> str:
    """A reference as LikeC4 reads it: from the innermost scope out, then a unique suffix."""
    parts = scope.split(".") if scope else []
    for i in range(len(parts), -1, -1):
        cand = ".".join(parts[:i] + [ref])
        if cand in elements:
            return cand
    hits = [f for f in elements if f.endswith("." + ref)]
    if len(hits) == 1:
        return hits[0]
    sys.exit(f"c4_deps: cannot resolve '{ref}' in '{scope}'")


def code_map(elements):
    """Code units -> element: .rs paths (relative to the root) and package names."""
    by_file: dict[str, str] = {}
    by_package: dict[str, str] = {}
    for fqn, (kind, title, link) in elements.items():
        if link and not link.startswith("http"):
            path = (MODEL.parent / link).resolve()
            rel = path.relative_to(ROOT).as_posix()
            if path.is_dir():
                cargo = path / "Cargo.toml"
                if cargo.exists():
                    by_package[tomllib.loads(cargo.read_text())["package"]["name"]] = fqn
            else:
                by_file[rel] = fqn
        elif kind == "crate":
            by_package.setdefault(title, fqn)
    return by_file, by_package


def dep_packages(cargo: Path) -> dict[str, str]:
    """[dependencies] of a Cargo.toml: the name the code uses -> the package name."""
    deps = tomllib.loads(cargo.read_text()).get("dependencies", {})
    root_ws = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"].get("dependencies", {})
    out = {}
    for key, spec in deps.items():
        package = key
        if isinstance(spec, dict):
            if spec.get("workspace"):
                spec = root_ws.get(key, {})
            if isinstance(spec, dict):
                package = spec.get("package", key)
        out[key.replace("-", "_")] = package
    return out


def rust_code(path: Path) -> str:
    """The Rust code of a file without its comments, strings and char literals (their content could look like a path),
    and without what follows `#[cfg(test)]`."""
    text = path.read_text().split("#[cfg(test)]", 1)[0]
    out = []
    i, n = 0, len(text)
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            i = text.find("\n", i)
            i = n if i < 0 else i
        elif text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    i += 1
        elif (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")) and (
            m := re.compile(r'b?r(#*)"').match(text, i)
        ):
            end = text.find('"' + m.group(1), m.end())
            out.append('""')
            i = n if end < 0 else end + 1 + len(m.group(1))
        elif c == '"':
            i += 1
            while i < n and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
            out.append('""')
            i += 1
        elif m := re.compile(r"'(?:\\(?:x\w\w|u\{\w+\}|.)|[^'\\])'").match(text, i):
            out.append("' '")
            i = m.end()
        else:
            out.append(c)
            i += 1
    return "".join(out)


def paths_after(code: str, prefix: str) -> list[list[str]]:
    """The paths under `prefix::`, braces of `use` expanded one level: `p::{a, b::c}` gives [a], [b, c]."""
    out = []
    for m in re.finditer(rf"(?<![\w:]){prefix}::((?:\w+::)*)(\{{[^{{}}]*\}}|\w+)", code):
        head = [s for s in m.group(1).split("::") if s]
        tail = m.group(2)
        if tail.startswith("{"):
            for item in tail[1:-1].split(","):
                segs = [s for s in item.strip().split("::") if s and s != "self"]
                out.append(head + segs[:2])
        else:
            out.append(head + [tail])
    return out


def lib_file(segs: list[str]) -> str | None:
    """firmware/src file of a lib path: the deepest of x/y.rs, x/mod.rs, x.rs that exists."""
    if not segs:
        return None
    for cand in ([f"{segs[0]}/{segs[1]}.rs"] if len(segs) > 1 else []) + [f"{segs[0]}/mod.rs", f"{segs[0]}.rs"]:
        if (LIB / cand).exists():
            return (LIB / cand).relative_to(ROOT).as_posix()
    return None


def crate_uses(code: str, crates: dict[str, str], shadowed: set[str]) -> set[str]:
    return {pkg for ident, pkg in crates.items() if ident not in shadowed and re.search(rf"(?<![\w:]){ident}::", code)}


def code_deps(by_file, by_package) -> set[tuple[str, str]]:
    deps: set[tuple[str, str]] = set()
    fw_crates = dep_packages(ROOT / "firmware" / "Cargo.toml")

    def add(src, dst):
        if src and dst and src != dst:
            deps.add((src, dst))

    # the binary
    for path in sorted(BIN.glob("*.rs")):
        src = by_file.get(path.relative_to(ROOT).as_posix())
        if not src:
            continue
        code = rust_code(path)
        siblings = []
        if path.name == "main.rs":
            mods = set(re.findall(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;", code, re.M))
            siblings += list(mods)
        else:
            mods = set()
        for prefix in ("crate", "super"):
            siblings += [p[0] for p in paths_after(code, prefix) if p]
        for name in siblings:
            add(src, by_file.get((BIN / f"{name}.rs").relative_to(ROOT).as_posix()))
        for segs in paths_after(code, "opencc600_firmware"):
            add(src, by_file.get(lib_file(segs)))
            if len(segs) == 1:
                # `use opencc600_firmware::ble;` then `ble::remote_link::X`
                for sub in re.findall(rf"(?<![\w:]){segs[0]}::(\w+)", code):
                    add(src, by_file.get(lib_file([segs[0], sub])))
        for pkg in crate_uses(code, fw_crates, mods):
            add(src, by_package.get(pkg))

    # the hardware layer
    for path in sorted(LIB.rglob("*.rs")):
        if BIN in path.parents:
            continue
        rel = path.relative_to(ROOT).as_posix()
        src = by_file.get(rel)
        if not src:
            continue
        code = rust_code(path)
        for segs in paths_after(code, "crate"):
            add(src, by_file.get(lib_file(segs)))
        if path.name != "mod.rs" and path.parent != LIB:
            # super:: of firmware/src/x/y.rs is x
            if re.search(r"(?<![\w:])super::", code):
                add(src, by_file.get(lib_file([path.parent.name])))
        for pkg in crate_uses(code, fw_crates, set()):
            add(src, by_package.get(pkg))

    # the crates
    for cargo in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        src = by_package.get(tomllib.loads(cargo.read_text())["package"]["name"])
        for pkg in dep_packages(cargo).values():
            add(src, by_package.get(pkg))
    return deps


def render(deps) -> str:
    lines = [
        "// Generated by tools/c4_deps.py from the code: do not edit, run it again.",
        "// The code dependencies docs/architecture.c4 does not already state.",
        "",
        "model {",
    ]
    lines += [f"  {s} -> {d}" for s, d in sorted(deps)]
    lines += ["}", ""]
    return "\n".join(lines)


def in_layer(fqn: str, layer: str) -> bool:
    return fqn.startswith(layer + ".")


def cycles(edges: set[tuple[str, str]]) -> list[list[str]]:
    """The strongly connected components of more than one node (Tarjan)."""
    graph: dict[str, list[str]] = {}
    for s, d in edges:
        graph.setdefault(s, []).append(d)
        graph.setdefault(d, [])
    index: dict[str, int] = {}
    low: dict[str, int] = {}
    stack: list[str] = []
    out = []

    def visit(v):
        index[v] = low[v] = len(index)
        stack.append(v)
        for w in graph[v]:
            if w not in index:
                visit(w)
                low[v] = min(low[v], low[w])
            elif w in stack:
                low[v] = min(low[v], index[w])
        if low[v] == index[v]:
            comp = []
            while True:
                w = stack.pop()
                comp.append(w)
                if w == v:
                    break
            if len(comp) > 1:
                out.append(sorted(comp))

    for v in sorted(graph):
        if v not in index:
            visit(v)
    return out


def violations(elements, relations, tags, deps, by_package) -> list[str]:
    """The rules of the architecture broken by the code, the declared exceptions left out."""
    excepted = {(s, d) for s, d, k, _ in relations if k in EXCEPTION}
    live = deps - excepted
    short = lambda f: f.removeprefix("cc600.esp32.")  # noqa: E731
    out = []

    # 1. no cycle between the modules of the binary
    for comp in cycles({(s, d) for s, d in live if in_layer(s, BIN_LAYER) and in_layer(d, BIN_LAYER)}):
        out.append(f"rule 1, a cycle between the modules of the binary: {', '.join(map(short, comp))}")

    # 2. nothing depends on #dev / #test, but themselves and the #root
    def tagged(f, *names):
        return bool(tags.get(f, set()) & set(names))

    for s, d in sorted(live):
        if tagged(d, "dev", "test") and not tagged(s, "dev", "test", "root"):
            out.append(f"rule 2, {short(s)} depends on {short(d)}, tagged #{' #'.join(sorted(tags[d]))}")

    # 3. the hardware layer uses only itself and HAL_MAY_USE
    package_of = {f: p for p, f in by_package.items()}
    for s, d in sorted(live):
        if in_layer(s, HAL_LAYER) and not tagged(s, "test") and not in_layer(d, HAL_LAYER):
            if package_of.get(d) not in HAL_MAY_USE:
                out.append(f"rule 3, the hardware layer uses application code: {short(s)} -> {short(d)}")

    # 4. the domain crates stay hardware independent
    for cargo in sorted((ROOT / "crates").glob("*/Cargo.toml")):
        package = tomllib.loads(cargo.read_text())["package"]["name"]
        fqn = by_package.get(package)
        if fqn and in_layer(fqn, DOMAIN_LAYER):
            for dep in sorted(dep_packages(cargo).values()):
                if HARDWARE_PACKAGES.match(dep):
                    out.append(f"rule 4, the domain crate {package} depends on {dep}")
    return out


def main() -> int:
    check = "--check" in sys.argv[1:]
    elements, relations, tags = parse_model(MODEL.read_text())
    by_file, by_package = code_map(elements)
    mapped = set(by_file.values()) | set(by_package.values())
    deps = code_deps(by_file, by_package)

    stated = {(s, d) for s, d, _, _ in relations}
    generated = render(d for d in deps if d not in stated)

    stale = [
        (s, d, k)
        for s, d, k, _ in relations
        if k not in NOT_CODE and s in mapped and d in mapped and (s, d) not in deps
    ]
    for s, d, k in stale:
        arrow = f"-[{k}]->" if k else "->"
        print(f"docs/architecture.c4: {s} {arrow} {d}: not in the code any more")

    broken = violations(elements, relations, tags, deps, by_package)
    for v in broken:
        print(v)
    failed = bool(stale or broken)

    if check:
        current = OUT.read_text() if OUT.exists() else ""
        if current != generated:
            print(f"{OUT.relative_to(ROOT)} is stale: run python3 tools/c4_deps.py")
            return 1
        return 1 if failed else 0
    OUT.write_text(generated)
    print(f"{OUT.relative_to(ROOT)}: {generated.count(' -> ')} dependencies")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
