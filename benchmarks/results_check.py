"""Parity rules shared by the runner, baseline comparison and Markdown report."""


def row_errors(row: dict, with_bun: bool) -> list[str]:
    """Legacy files have no Bun column. Rust-only controls have no JS counterpart."""
    errors = []
    sides = ["rust"]
    if row.get("has_ts", "ts" in row):
        sides.append("ts")
        if with_bun:
            sides.append("bun")
    checksums = {}
    for side in sides:
        if f"{side}_error" in row:
            errors.append(f"{side}: {row[f'{side}_error']}")
        elif (row.get(side) or {}).get("checksum") is None:
            errors.append(f"{side}: missing result")
        else:
            checksums[side] = row[side]["checksum"]
    if len(set(checksums.values())) > 1:
        errors.append(f"checksum mismatch: {checksums}")
    return errors


def problems(data: dict) -> list[str]:
    """A bad repeat, footprint failure or missing result invalidates a run."""
    errors = []
    for lib, sides in data.get("baselines", {}).items():
        for side, baseline in sides.items():
            if baseline.get("kind") != "baseline":
                errors.append(f"{lib}/{side}: {baseline.get('error', 'invalid baseline')}")
    for row in data["rows"]:
        for error in row_errors(row, "bun" in data["meta"]):
            errors.append(f"{row['lib']}/{row['case']}: {error}")
    return errors
