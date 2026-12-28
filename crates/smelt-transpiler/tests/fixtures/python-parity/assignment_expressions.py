from dataclasses import dataclass


@dataclass
class Node:
    name: str
    next: "Node | None" = None


def lookup(key: str) -> int | None:
    print("lookup", key)
    return {"a": 1, "b": 0}.get(key)


def chain(node: Node | None) -> list[str]:
    names: list[str] = []
    current = node
    while (step := current) is not None:
        names.append(step.name)
        current = step.next
    return names


def first_long(words: list[str]) -> str | None:
    if any(len(found := word) > 3 for word in words):
        return found
    return None


def both(key: str) -> int:
    if (value := lookup(key)) is not None and value > 0:
        return value + 1
    elif value == 0:
        return -1
    return 0


def lookup_text(key: str) -> str | None:
    return key or None


total = 0


def count(n: int) -> int:
    global total
    return (total := total + n) * 2


def main() -> None:
    print(chain(Node("a", Node("b", Node("c")))))
    print(first_long(["a", "bcde", "f"]), first_long(["a"]))
    print(both("a"), both("b"), both("c"))
    print(count(2), count(3), total)
    values = [1, 5, 9]
    print([half for v in values if (half := v // 2) > 1], half)
    print({k: size for k in ["x", "yy"] if (size := len(k))}, size)
    print([(last := v) for v in values], last)
    partial = 0
    print([partial := partial + v for v in values], partial)
    pairs = [
        (n, m)
        for text in ["1", "a", "3"]
        if (n := lookup(text)) is None
        for m in range(2)
    ]
    print(pairs)
    x = 1 if (y := 10) > 5 else 0
    print(x, y, (lambda a: (b := a + 1) * b)(2))
    text = lookup_text("q")
    if text and (text := None) is None:
        print(text)
    while (line := values.pop() if values else None) is not None:
        print("line", line)
    print(f"{(w := 3)} {w}")


main()


def text_of(key: str) -> str | None:
    return {"a": "x", "b": ""}.get(key)


def conditions() -> None:
    if output := text_of("a"):
        print(output.upper())
    while (n := len(output or "")) > 3:
        print(n)
        break
    print([y for x in [1, 2, 3] if (y := x * 2) > 2], (z := 5) + z)
    if unknown := set([1, 2]) - set([1]):
        print(sorted(unknown))
    if not (m := text_of("b")):
        print(repr(m))


conditions()
