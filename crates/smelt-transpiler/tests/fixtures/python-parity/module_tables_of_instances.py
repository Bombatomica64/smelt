from typing import NamedTuple


class Library(NamedTuple):
    deps: bool
    smelt: list[str]


LIBRARIES = {
    "a": Library(deps=True, smelt=["build"]),
    "b": Library(deps=False, smelt=["x"]),
}


def main() -> None:
    results = [library for library in LIBRARIES]
    print(results, LIBRARIES["a"].deps, list(LIBRARIES))


main()
