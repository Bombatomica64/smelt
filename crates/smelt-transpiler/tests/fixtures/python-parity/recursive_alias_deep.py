type Json = None | int | str | list[Json] | dict[str, Json]


def main() -> None:
    nested: Json = []
    for turn in range(200000):
        nested = [nested] if turn % 2 == 0 else {"at": nested}
    levels = 0
    at: Json = nested
    while True:
        if isinstance(at, list) and at:
            at = at[0]
        elif isinstance(at, dict):
            at = at["at"]
        else:
            break
        levels += 1
    print(levels)


main()
