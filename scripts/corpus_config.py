"""Shared corpus inputs for generation and erasure reporting."""

from pathlib import Path
from typing import TypedDict

#: Where checkout-library clones each library.
REPOS = Path("target/compat-repos")

#: The smelt binary the build job compiled.
SMELT = "target/debug/smelt"

#: Per library: npm dependencies to install, and the `smelt` arguments that
#: generate it (after `--manifest-path <clone>/Smelt.toml`). Each
#: `--allow-type-errors` is explained where the regression job runs it.
class Library(TypedDict):
    deps: bool
    smelt: list[str]


LIBRARIES: dict[str, Library] = {
    "remeda": {"deps": True, "smelt": ["build"]},
    "radash": {"deps": False, "smelt": ["build", "--allow-type-errors"]},
    "ts-pattern": {"deps": False, "smelt": ["build", "--allow-type-errors"]},
    "date-fns": {"deps": False, "smelt": ["build"]},
    "hono": {"deps": False, "smelt": ["build"]},
    # `probe` runs the same whole-crate build and also writes the blocker
    # report the es-toolkit job gates on.
    "es-toolkit": {
        "deps": False,
        "smelt": ["probe", "--allow-type-errors", "--format", "json", "--output", "probe.json"],
    },
}
