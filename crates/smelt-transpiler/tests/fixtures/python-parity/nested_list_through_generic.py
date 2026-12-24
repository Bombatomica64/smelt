from typing import TypeVar
T = TypeVar("T")
def count(value: T, seen: list[T]) -> int:
    seen.append(value)
    picked = value if len(seen) > 0 else None
    if picked is None:
        print("nothing")
    return len(seen)
def main() -> None:
    seen: list[list[int]] = []
    row = [1]
    print(count(row, seen))
    row.append(2)
    print(row, seen)
    print(count(row, seen))
    row.append(3)
    print(row, seen)
main()
