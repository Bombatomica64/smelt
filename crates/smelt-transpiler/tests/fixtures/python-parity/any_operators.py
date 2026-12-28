"""Arithmetic of values of no static type: what they hold decides it."""

from typing import Any


def pick(name: str) -> Any:
    table: dict[str, Any] = {
        "list": [3, 1, 2],
        "text": "abc",
        "tuple": (1, "x"),
        "int": 7,
        "float": 2.5,
        "bool": True,
        "dict": {"b": 1, "a": 2},
        "set": {4},
        "other": {4, 5},
    }
    return table[name]


def tried(name: str, other: str) -> None:
    a = pick(name)
    b = pick(other)
    for op in ("//", "%", "**", "<<", ">>", "&", "|", "^", "-u", "+u", "~"):
        try:
            if op == "//":
                r = a // b
            elif op == "%":
                r = a % b
            elif op == "**":
                r = a**b
            elif op == "<<":
                r = a << b
            elif op == ">>":
                r = a >> b
            elif op == "&":
                r = a & b
            elif op == "|":
                r = a | b
            elif op == "^":
                r = a ^ b
            elif op == "-u":
                r = -a
            elif op == "+u":
                r = +a
            else:
                r = ~a
            print(op, repr(r), end="; ")
        except TypeError as error:
            print(op, error, end="; ")
    print()


tried("int", "int")
tried("int", "float")
tried("float", "int")
tried("set", "other")
tried("text", "int")
tried("dict", "dict")
tried("list", "int")
