"""A bare @lru_cache (128 entries) on a recursion of ~17 million calls.

Every hit, miss and eviction must be O(1) for this to finish in seconds, and
the number of body executions depends on exactly which entries the cache
keeps: a hit refreshes its entry, a miss on a full cache evicts the least
recently used one, and a result is stored after the call returns.
"""

from functools import lru_cache

computed = 0
order: list[int] = []


@lru_cache
def ways(total: int, largest: int) -> int:
    global computed
    computed += 1
    if total == 0:
        return 1
    if total < 0 or largest == 0:
        return 0
    return ways(total - largest, largest) + ways(total, largest - 1)


@lru_cache(maxsize=3)
def tracked(n: int) -> int:
    order.append(n)
    if n < 2:
        return n
    return tracked(n - 1) + tracked(n - 2)


def main() -> None:
    print(ways(100, 50))
    print("bodies run:", computed)
    print(ways(100, 50), "bodies run:", computed)
    print(tracked(12))
    print(len(order), order[:20])
    for n in [3, 12, 5, 11, 3]:
        tracked(n)
    print(len(order), order[-10:])


if __name__ == "__main__":
    main()
