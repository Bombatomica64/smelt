# `startswith` and `endswith` with several affixes and with bounds, and `casefold`.
from typing import Any

IMAGES = (".png", ".jpg", ".gif")


def kind(name: str) -> str:
    if name.endswith(IMAGES):
        return "image"
    if name.endswith((".md", ".txt")):
        return "text"
    return "other"


def starts(text: str, affixes: tuple[str, ...]) -> bool:
    return text.startswith(affixes)


def either(text: str, affix: str | tuple[str, ...]) -> bool:
    return text.startswith(affix)


def told(text: str) -> str:
    print("read", text)
    return text


for name in ("a.png", "b.txt", "c.rs", ".jpg", ""):
    print(name, kind(name))
print(starts("banana", ("x", "ba")), starts("banana", ()), starts("", ("",)))
print(either("banana", "ban"), either("banana", ("x", "y")), either("banana", ("x", "b")))
print("banana".startswith(()), "banana".startswith(("",)))
print(told("banana").startswith((told("x"), told("b"), told("c"))))
for start in (-9, -2, 0, 2, 6, 7, 2**70):
    print(start, "banana".startswith("na", start), "banana".endswith("na", start), "banana".startswith("", start))
for end in (-9, -1, 0, 4, 6, 99):
    print(end, "banana".startswith(("ba", "na"), 0, end), "banana".endswith(("an", "na"), 1, end), "banana".endswith("", 2, end))
print("banana".startswith("na", None, 3), "banana".startswith("na", 2, None), "èéê".startswith("é", 1, 2))
affixes: tuple[str, ...] = ("né", "x")
print("née".startswith(affixes, 0), "xnée".startswith(affixes, 1, 3))

for text in ("Straße", "ΣΊΣΥΦΟΣ", "İ", "ŉ", "ﬃ", "ᾳ", "Ꭰ", "ꭰ", "plain", "MiXeD 12", ""):
    print(text.casefold(), len(text.casefold()), text.casefold() == text.lower())
folded = 0
for code in range(0x110000):
    if not 0xD800 <= code < 0xE000:
        for char in chr(code).casefold():
            folded = (folded * 31 + ord(char)) % 1000000007
print(folded)
untyped: Any = "Straße"
print(untyped.casefold(), sorted(["b", "A", "ß", "c"], key=str.casefold))
