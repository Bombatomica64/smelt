"""`round(x, n)` of several hundred thousand floats: ties, decimals, and every size."""


def checked(kind: str, count: int) -> None:
    state, total, last = 88172645463325252, 0, 0.0
    for at in range(count):
        state = (state * 6364136223846793005 + 1442695040888963407) % 18446744073709551616
        places = state % 9 - 2
        drawn = state // 4096
        if kind == "ties":
            value = (drawn % 2000001 - 1000000) / 8
        elif kind == "halves":
            value = (drawn % 2000001 - 1000000) * 0.005
        elif kind == "cents":
            value = (drawn % 1000000) / 1000
        else:
            value = float(drawn % 9007199254740992) * 2.0 ** (drawn % 300 - 200)
        last = round(value, places)
        for letter in repr(last):
            total = (total * 31 + ord(letter)) % 2305843009213693951
    print(kind, count, total, last)


for kind in ["ties", "halves", "cents", "sizes"]:
    checked(kind, 75000)
print(round(2.675, 2), round(0.5, 0), round(1.5, 0), round(-2.5, 0), round(-0.04, 1), round(0.125, 2), round(0.375, 2))
print(round(1e300, 5), round(5e-324, 323), round(5e-324, 324), round(1.25, 400), round(25.0, -1), round(25.5, -1), round(35.0, -1), round(-4.0, -1))
