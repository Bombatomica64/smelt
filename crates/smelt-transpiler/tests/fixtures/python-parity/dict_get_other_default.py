"""The default of `dict.get` may have another type, and a module knows its text.

Lines keep what they have
  beyond the indentation they share.
"""

PAIRS: dict[str, tuple[int, str]] = {"a": (1, "b")}
NAMES: dict[str, list[str]] = {"a": ["q"]}
RULES = {"a/": ("x", "y"), "b/": ("z",)}


def said(what: str) -> str:
    """Print and answer `what`."""
    print("asked", what)
    return what


def is_known(folder: str, crate: str) -> bool:
    """Whether a rule of `folder` names `crate`."""
    return crate in RULES.get(f"{folder}/", ())


print(is_known("a", "x"), is_known("b", "x"), is_known("c", "x"))
print(PAIRS.get("a", ()), PAIRS.get("z", ()), PAIRS.get("z", None))
print(NAMES.get("a", 3), NAMES.get("z", 3), NAMES.get("z", ("t",)))
print(NAMES.get(said("a"), said("not needed")))
found = PAIRS.get("a", "none")
if isinstance(found, str):
    print("text", found)
else:
    print("pair", found[0] + 1)
print(__doc__)
