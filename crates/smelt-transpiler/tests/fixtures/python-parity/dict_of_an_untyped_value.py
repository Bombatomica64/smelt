from typing import Any


def main(a: Any) -> None:
    print(dict(a))


main({"k": 1})
main([("k", 1), ("j", 2)])
try:
    main([1])
except TypeError as error:
    print(error)
try:
    main([(1, 2, 3)])
except ValueError as error:
    print(error)
