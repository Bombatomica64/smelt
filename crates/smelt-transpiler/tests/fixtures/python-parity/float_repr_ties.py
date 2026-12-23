# `repr(float)` is the shortest text that reads back; of two equally close ones
# it is the one with the even last digit. The layout turns exponential below
# 1e-4 and from 1e16.
values: list[float] = [
    562949953421312.25, 562949953421312.75, -562949953421312.25,
    201728788855816.625, 1190881154739941.25, 243765813951479.125,
    0.1, 1.0 / 3.0, 100.0, 123456789012345.0, 1e15, 9999999999999998.0, 1e16,
    1.5e16, 0.0001, 0.00012345, 0.00001, 1.25e-7, -0.0, 5e-324, 1e300,
]
for value in values:
    print(value, repr(value), f"{value}")
print(values)

digest = 0
state = 88172645463325252
for i in range(5000):
    state = (state * 6364136223846793005 + 1442695040888963407) % 18446744073709551616
    value = float(4503599627370496 + state // 4096) / float(2 ** (1 + i % 24))
    for ch in str(value):
        digest = (digest * 31 + ord(ch)) % 4294967291
print(digest)
