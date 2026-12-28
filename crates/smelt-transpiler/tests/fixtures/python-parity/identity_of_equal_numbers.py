def same(one: object, other: object) -> bool:
    return one is other


print(same(1, True), same(0, False), same(1.0, 1), same(True, True))
