#!/usr/bin/env python3
"""Generates src-tauri/src/steps/known.rs from topgrade's src/step.rs.

For every step it records the identifier topgrade accepts in `[misc] disable`
(the `Step` variant in snake_case, as topgrade's serde/clap/strum attributes
derive it), the names topgrade prints for it in its end-of-run summary (the
key passed to `runner.execute`), and whether it can run on Linux and macOS
(from the `#[cfg(...)]` attributes around those calls).

Usage:
  git clone --depth 1 --branch vX.Y.Z https://github.com/topgrade-rs/topgrade
  scripts/gen-topgrade-steps.py path/to/topgrade > src-tauri/src/steps/known.rs
"""

import re
import subprocess
import sys
from pathlib import Path

OSES = ("linux", "macos")


def snake_case(name: str) -> str:
    """heck's snake_case for the identifiers in `Step` (`ClamAvDb` → `clam_av_db`, `AM` → `am`)."""
    words = re.findall(r"[A-Z]+(?=[A-Z][a-z]|$|\d)|[A-Z]?[a-z]+\d*|[A-Z]+\d*|\d+", name)
    return "_".join(w.lower() for w in words)


def eval_cfg(expr: str, os: str) -> bool:
    """Evaluates a `cfg(...)` predicate for `os` (only what step.rs uses)."""
    expr = expr.strip()
    m = re.fullmatch(r"(not|any|all)\((.*)\)", expr, re.S)
    if m:
        args = split_args(m.group(2))
        if m.group(1) == "not":
            return not eval_cfg(args[0], os)
        values = [eval_cfg(a, os) for a in args]
        return any(values) if m.group(1) == "any" else all(values)
    m = re.fullmatch(r'target_os\s*=\s*"(\w+)"', expr)
    if m:
        return m.group(1) == os
    if expr == "unix":
        return True
    if expr == "windows":
        return False
    m = re.fullmatch(r'feature\s*=\s*"[\w-]+"', expr)
    if m:
        return True  # Release builds enable topgrade's optional features.
    raise ValueError(f"unknown cfg: {expr}")


def split_args(s: str) -> list[str]:
    args, depth, cur = [], 0, ""
    for c in s:
        if c == "," and depth == 0:
            args.append(cur)
            cur = ""
            continue
        depth += c == "("
        depth -= c == ")"
        cur += c
    if cur.strip():
        args.append(cur)
    return [a.strip() for a in args]


def parse(source: str):
    enum = re.search(r"pub enum Step \{(.*?)\n\}", source, re.S).group(1)
    enum = re.sub(r"//[^\n]*", "", enum)
    variants = [v.strip() for v in enum.split(",") if v.strip()]
    deprecated = re.search(r"DEPRECATED_STEPS: \[Step; \d+\] = \[(.*?)\]", source).group(1)
    deprecated = {v.strip().removeprefix("Step::") for v in deprecated.split(",") if v.strip()}

    body = source[source.index("match *self {") :]
    # Cut at the end of the `run` match (first line closing it at its indent).
    body = body[: body.index("\n        }\n")]

    steps = {v: {"names": [], "oses": set()} for v in variants}
    current = None
    # Stack of (brace depth at which the cfg block ends, allowed OSes).
    blocks: list[tuple[int, set]] = []
    depth = 0
    pending_cfg = None  # OSes allowed by a cfg attribute waiting for its item
    attr = None  # multi-line attribute being collected
    for line in body.split("\n")[1:]:
        stripped = line.strip()
        if attr is not None:
            attr += " " + stripped
            if attr.count("(") == attr.count(")"):
                pending_cfg, attr = cfg_oses(attr), None
            continue
        if stripped.startswith("#[cfg("):
            if stripped.count("(") == stripped.count(")"):
                pending_cfg = cfg_oses(stripped)
            else:
                attr = stripped
            continue
        arm = re.match(r"^ {12}(\w+)\s*=>", line)
        if arm:
            current = arm.group(1)
            blocks = [b for b in blocks if b[0] < depth]
        allowed = set(OSES)
        for _, oses in blocks:
            allowed &= oses
        for call in re.finditer(r"runner\.execute\(\s*(\*self|\w+)\s*,\s*([^,]+),", line):
            target = current if call.group(1) == "*self" else call.group(1)
            oses = allowed & (pending_cfg if pending_cfg is not None else set(OSES))
            key = call.group(2).strip()
            literal = re.fullmatch(r'"([^"]*)"', key)
            # Names of Windows/BSD-only calls never show up on Linux or macOS.
            if literal and oses and literal.group(1) not in steps[target]["names"]:
                steps[target]["names"].append(literal.group(1))
            steps[target]["oses"] |= oses
            pending_cfg = None
        opens, closes = line.count("{"), line.count("}")
        if pending_cfg is not None and stripped == "{":
            blocks.append((depth + 1, pending_cfg))
            pending_cfg = None
        elif pending_cfg is not None and stripped and not stripped.startswith("//"):
            pending_cfg = None  # The attribute applied to some other item.
        depth += opens - closes
        blocks = [b for b in blocks if b[0] <= depth]
    return variants, steps, deprecated


def cfg_oses(attr: str) -> set:
    expr = re.fullmatch(r"#\[cfg\((.*)\)\]", attr.strip(), re.S).group(1)
    return {os for os in OSES if eval_cfg(expr, os)}


def main():
    repo = Path(sys.argv[1])
    source = (repo / "src/step.rs").read_text()
    version = subprocess.run(
        ["git", "-C", str(repo), "describe", "--tags", "--always"],
        capture_output=True, text=True, check=True,
    ).stdout.strip()
    variants, steps, deprecated = parse(source)
    out = []
    out.append(f"// Generated by scripts/gen-topgrade-steps.py from topgrade {version}")
    out.append("// (src/step.rs). Do not edit by hand; re-run the script for a new topgrade.")
    out.append("")
    out.append("use super::KnownStep;")
    out.append("")
    out.append(f'pub const SOURCE_VERSION: &str = "{version.removeprefix("v")}";')
    out.append("")
    out.append("pub const STEPS: &[KnownStep] = &[")
    for v in variants:
        s = steps[v]
        names = ", ".join('"' + n.replace("\\", "\\\\").replace('"', '\\"') + '"' for n in s["names"])
        out.append("    KnownStep {")
        out.append(f'        id: "{snake_case(v)}",')
        out.append(f"        names: &[{names}],")
        out.append(f"        linux: {str('linux' in s['oses']).lower()},")
        out.append(f"        macos: {str('macos' in s['oses']).lower()},")
        out.append(f"        deprecated: {str(v in deprecated).lower()},")
        out.append("    },")
    out.append("];")

    # Format like `cargo fmt` so CI's format check passes.
    text = "\n".join(out) + "\n"
    formatted = subprocess.run(
        ["rustfmt", "--edition", "2021", "--emit", "stdout"],
        input=text, capture_output=True, text=True, check=True,
    ).stdout
    sys.stdout.write(formatted)


if __name__ == "__main__":
    main()
