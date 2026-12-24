def both(b: bool, c: bool, n: int) -> None:
    print(b + c, b - c, b * 3, 3 * b, b / 2, b // 1, b % 2, b**2, 2**b, b << 2, b >> 1)
    print(
        b & c, b | c, b ^ c, b & n, n | b, b ^ n, b + 1.5, 2.5 * b, b < c, b < 2, b == n
    )
    print("ab" * b, [1] * b, (b + c) * 2, -b + 1)
    n += b
    total = 0
    for flag in [b, c, b]:
        total += flag
    print(n, total)


def held(x: int, b: bool) -> None:
    print(x & b, b | x, x ^ b, x & x, x + b)


both(True, False, 6)
both(False, True, 1)
held(True, True)
held(3, True)
