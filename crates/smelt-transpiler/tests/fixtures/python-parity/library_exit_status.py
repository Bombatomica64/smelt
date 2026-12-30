"""How a program ends: its status, and what it writes to standard error."""

import sys


def leave(how: str) -> None:
    """End the program the way `how` names."""
    if how == "nothing":
        sys.exit()
    if how == "number":
        sys.exit(7)
    if how == "wide":
        sys.exit(300)
    if how == "negative":
        sys.exit(-1)
    if how == "truth":
        sys.exit(len(how) == 5)
    if how == "text":
        sys.exit("it stopped")
    if how == "raised":
        raise SystemExit(3)
    if how == "failed":
        raise ValueError("no such way")


def main(arguments: list[str]) -> int:
    """Leave as the first argument says, or return a status."""
    print("start", len(arguments))
    try:
        for how in arguments:
            leave(how)
    except SystemExit as stop:
        print("leaves with", stop.code)
        raise
    finally:
        print("cleaned up")
    return len(arguments)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
