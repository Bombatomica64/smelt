"""A program ended by a function it holds in a list or a dictionary."""

import sys
from collections.abc import Callable


def number() -> None:
    """End the program with a status."""
    print("number")
    sys.exit(7)


def nothing() -> None:
    """End the program well."""
    print("nothing")
    sys.exit()


def text() -> None:
    """End the program with a message."""
    print("text")
    sys.exit("it stopped")


def failed() -> None:
    """End the program by an error."""
    print("failed")
    raise ValueError("no such way")


def goes_on() -> None:
    """Return."""
    print("goes on")


def cleaned() -> None:
    """End the program inside a `try`."""
    try:
        number()
    finally:
        print("cleaned up")


WAYS: dict[str, Callable[[], None]] = {
    "number": number,
    "nothing": nothing,
    "text": text,
    "failed": failed,
    "goes_on": goes_on,
    "cleaned": cleaned,
}

for held in [goes_on, WAYS[sys.argv[1] if len(sys.argv) > 1 else "goes_on"]]:
    held()
print("the end")
