from collections import Counter, OrderedDict, defaultdict, deque


class Queue:
    def __init__(self) -> None:
        self.waiting = deque([1], maxlen=3)
        self.counts = Counter("ab")


def deques() -> None:
    line = deque([1])
    alias = line
    line += [2]
    line += (3, 4)
    line += {5: "five"}
    print(line, alias, line is alias)
    line += line
    line *= 2
    print(len(line), alias[-1])
    print(
        deque([1]) + deque([7]),
        deque([1, 2]) * 2,
        2 * deque([1]),
        deque([1]) * 0,
        deque([1]) * True,
    )
    short = deque([1, 2, 3], maxlen=4)
    print(short + deque([4, 5]), short * 3)
    short *= -1
    print(short, alias)


def mappings() -> None:
    ordered = OrderedDict([("a", 1)])
    alias = ordered
    ordered |= {"b": 2}
    print(alias, ordered | {"c": 3, "a": 0}, {"c": 3, "a": 0} | ordered)
    found: defaultdict[str, int] = defaultdict(int, {"a": 1})
    kept = found
    found |= {"b": 2}
    print(kept, found | {"c": 3}, {"c": 3} | found, found | ordered)
    print(({"z": 1} | found)["missing"], len(found))


def counters() -> None:
    counts = Counter("aab")
    alias = counts
    counts += Counter("bc")
    print(counts, alias)
    counts -= Counter("aaab")
    print(counts, alias, counts is alias)
    counts |= Counter({"z": 2, "b": -1})
    print(counts, alias)
    counts &= Counter({"z": 1, "b": 5})
    print(counts, alias)
    print(Counter("aab") | Counter("bbc"), Counter("aab") & Counter("abb"))
    print(Counter({"a": 1, "b": -2}) | Counter({"b": -1}))
    counts -= counts
    print(counts, alias)


def places() -> None:
    queue = Queue()
    waiting, counts = queue.waiting, queue.counts
    queue.waiting += [2, 3, 4]
    queue.counts += Counter("b")
    print(waiting, counts)
    lines = {"a": deque([1])}
    first = lines["a"]
    lines["a"] += [2]
    print(first, lines)


shared = deque([1])


def share() -> None:
    global shared
    before = shared
    shared += [2]
    print(before, shared)


deques()
mappings()
counters()
places()
share()
