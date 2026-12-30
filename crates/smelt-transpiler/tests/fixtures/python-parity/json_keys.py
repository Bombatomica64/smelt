import json


def main() -> None:
    a: dict[int, str] = {1: "a", -20: "b", 10**30: "c"}
    c: dict[bool, list[int]] = {True: [1], False: []}
    print(json.dumps(a), json.dumps(c))
    print(json.dumps(a).encode("utf-8"))
    print(json.dumps({"in": a}), json.dumps([c], indent=2))


main()
