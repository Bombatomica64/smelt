from __future__ import annotations

_cache: dict[int, str] | None = None
_log: list[str] | None = None
count: int | None = None
ready: list[int] | None = [1]


def slow(key: int) -> str:
    note("slow")
    return str(key * 2)


def note(text: str) -> None:
    global _log
    if _log is None:
        _log = []
    _log.append(text)


def lookup(key: int) -> str:
    global _cache
    if _cache is None:
        _cache = {}
    if key not in _cache:
        _cache[key] = slow(key)
    return _cache[key]


def clear() -> None:
    global _cache
    _cache = None


def size() -> int:
    if _cache is None:
        return -1
    return len(_cache)


def bump() -> int:
    global count
    if count is None:
        count = 0
    count += 1
    return count


def cleared() -> str:
    global _cache
    _cache = {7: "seven"}
    clear()
    return f"{_cache} {_cache is None} {_cache == None}"


print(size(), lookup(2), lookup(2), lookup(3), size())
print(_cache, _log)
clear()
print(size(), bump(), bump(), count)
print(cleared())
ready.append(2)
print(ready)
