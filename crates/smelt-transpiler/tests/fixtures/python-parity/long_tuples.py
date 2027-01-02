import json
from typing import Any

WORDS = {"it": ("il", "la", "per", "di", "a", "da", "in", "con"), "en": ("the", "and")}


def show(value: Any) -> str:
    return f"{value!r} {len(value)}"


def count(text: str) -> dict[str, int]:
    return {name: len([word for word in words if word in text]) for name, words in WORDS.items()}


seven = (1, "b", 2.5, None, True, "f", 7)
twelve = (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, "l")
held: dict[tuple[int, int, int, int, int, int, int], str] = {(1, 2, 3, 4, 5, 6, 7): "k"}
row: dict[str, Any] = {"t": seven}
print(seven, twelve, show(seven), show(twelve), row)
print(count("il the la"), held, held[(1, 2, 3, 4, 5, 6, 7)], (1, 2, 3, 4, 5, 6, 7) in held)
print(json.dumps(seven), json.dumps({"a": twelve}))
print({twelve, twelve} == {twelve}, seven == row["t"])
