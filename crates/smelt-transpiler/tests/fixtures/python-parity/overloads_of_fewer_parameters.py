"""Overloads that differ in how many parameters they have."""

from typing import overload


@overload
def cut(text: str) -> int: ...
@overload
def cut(text: str, sep: str) -> str: ...
def cut(text: str, sep: str | None = None) -> int | str:
    if sep is None:
        return len(text)
    return sep + text


@overload
def area(side: int) -> int: ...
@overload
def area(side: int, *, name: str) -> str: ...
def area(side: int, *, name: str | None = None) -> int | str:
    if name is None:
        return side * side
    return name * side


print(cut("abc") + 1)
print(cut("abc", "-").upper())
print(cut("abc", sep="+").upper())
print(area(3) + 1)
print(area(3, name="ab").upper())


@overload
def join(text: str) -> int: ...
@overload
def join(text: str, sep: str) -> str: ...
def join(text: str, sep: str | None = None) -> int | str:
    found: int | str = len(text)
    if sep is not None:
        found = sep + text
    return found


print(join("abc") + 1)
print(join("abc", "-").upper(), join("abc", sep="+").upper())


@overload
def pad(text: str) -> int: ...
@overload
def pad(text: str, width: int) -> str: ...
def pad(text: str, width: int = 0) -> int | str:
    found: int | str = len(text)
    if width > 0:
        found = "-" * width + text
    return found


print(pad("abc") + 1)
print(pad("abc", 2).upper(), pad("abc", width=1).upper())
