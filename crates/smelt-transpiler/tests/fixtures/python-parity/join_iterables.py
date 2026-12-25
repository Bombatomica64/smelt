from collections import deque
from typing import Iterator


def spelled(count: int) -> Iterator[str]:
    for at in range(count):
        yield str(at)


def main() -> None:
    ages = {"ann": 3, "bob": 4}
    words: tuple[str, ...] = ("x", "y", "z")
    print(",".join(ages), "-".join(ages.keys()), "".join({"one"}))
    print("+".join(("a", "b")), "+".join(words[1:]), "/".join("abc"))
    print("".join(frozenset(["f"])), " ".join(deque(["p", "q"])), "|".join(spelled(3)))
    print("[" + ",".join(sorted(ages)) + "]", ",".join(word * 2 for word in words))
    ages["cy"] = 5
    del ages["ann"]
    print(";".join(ages))


main()
