# The text of floats over the whole range of a double: the edges one by one,
# the sweeps as a checksum of every text and a few of them in full.

edges: list[float] = [
    0.0, -0.0, 1.0, -1.0, 0.1, 0.1 + 0.2, 100.0, 123456789.0, 1.5, -2.25,
    1e15, 9999999999999998.0, 1e16, -1e16, 1.2e16, 1e21, 1e22, 1.5e100,
    0.0001, 0.00012, 9.999e-05, 1e-05, -1.5e-07,
    9007199254740991.0, 9007199254740992.0, 9007199254740994.0,
    5e-324, 1e-323, 2.225073858507201e-308, 2.2250738585072014e-308, 1.7976931348623157e308,
    562949953421312.25, 562949953421312.75, 5e-08,
]
for value in edges:
    print(value, str(value), repr(value), f"{value}", [value])


def fold(total: int, text: str) -> int:
    for char in text:
        total = (total * 31 + ord(char)) % 4294967291
    return (total * 31 + 10) % 4294967291


total = 0
power = 5e-324
for i in range(2098):
    total = fold(total, repr(power))
    if i < 2097:
        power = power * 2.0
print("powers of two", total, power)

total = 0
for i in range(5000):
    total = fold(total, str(i / 10))
    total = fold(total, str(i * 1e-08))
    total = fold(total, str(i * 1e13))
    total = fold(total, str(562949953421312 + i * 7 + 0.25))
print("decimals", total)

# Random fractions at every exponent.
total = 0
state = 706
scale = 1e-300
for i in range(10000):
    state = (state * 48271) % 2147483647
    value = state / 2147483647 * scale
    total = fold(total, repr(value))
    if i % 2500 == 1:
        print(value)
    scale = scale * 1.148 if scale < 1e300 else 1e-300
print("random", total)
