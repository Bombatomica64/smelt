def total(weights: dict[float, str]) -> float:
    found = 0.0
    for key in weights:
        found += key
    return found


def main() -> None:
    names: dict[float, str] = {1.5: "a", 2.0: "b"}
    names[1.5] = "c"
    names[0.0] = "zero"
    print(names[1.5], names[2.0], names[-0.0], len(names), 3.5 in names)
    for key, name in names.items():
        print(key, name)
    print(names.get(9.5, "none"), names.pop(2.0), len(names), total(names))
    del names[1.5]
    print(1.5 in names, list(names.values()))
    try:
        print(names[7.5])
    except KeyError as error:
        print(error)


main()
