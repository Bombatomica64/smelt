from typing import LiteralString


def after(flag: bool) -> str:
    text: str | None = None
    while text is None:
        if flag:
            text = "yes"
        else:
            text = "no"
            break
    return text.upper()


def plain() -> str:
    word = "a"
    big = word.upper()
    return big


def pieces(flag: bool) -> list[str]:
    word = "a b"
    parts = word.split(" ")
    out: list[str] = [part for part in parts]
    text = "x" if flag else "y"
    out.append(text.strip())
    many = {text.upper(): text.lower()}
    for key in many:
        out.append(key + many[key])
    return out


def table(name: LiteralString, also: LiteralString | None = None) -> LiteralString:
    return "select " + name + (also or "")


print(after(True), after(False), plain(), pieces(True), pieces(False))
print(table("one"), table("one", "two").title(), len(table("a")))
