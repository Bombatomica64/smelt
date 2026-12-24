def replaced() -> int:
    xs = [1, 2, 3]
    total = 0
    for x in xs:
        xs = [100]
        total += x
    return total


def appended() -> str:
    xs = [1, 2]
    out = ""
    for x in xs:
        out += str(x)
        if len(xs) < 5:
            xs.append(x + 10)
    return out


def appended_then_replaced() -> str:
    xs = [1, 2]
    out = ""
    for x in xs:
        out += str(x)
        if x == 1:
            xs.append(7)
        if x == 2:
            xs = [9]
            xs.append(10)
    return out + "|" + str(len(xs))


def same_name() -> str:
    s = "abc"
    out = ""
    for s in s:
        out += s + "."
    return out


def text() -> str:
    t = "abc"
    out = ""
    for c in t:
        t = "z"
        out += c
    return out + t


def in_place() -> str:
    xs = [1, 2]
    out = ""
    for x in xs:
        out += str(x)
        if x < 3:
            xs += [x + 2]
    return out


def levels(adj: list[list[int]]) -> str:
    level = [0]
    seen = [0]
    following: list[int] = []
    out = ""
    for v in level:
        out += str(v)
        for w in adj[v]:
            if w not in seen:
                seen.append(w)
                following.append(w)
        level = following
        following = []
    return out + "|" + str(len(level))


def numbered() -> str:
    xs = ["a", "b"]
    out = ""
    for i, x in enumerate(xs):
        xs = ["z"]
        out += str(i) + x
    return out


def keyed() -> str:
    d = {"a": 1, "b": 2}
    out = ""
    for k in d:
        d = {"z": 9}
        out += k
    d = {"a": 1, "b": 2}
    for k, v in d.items():
        d = {"z": 9}
        out += k + str(v)
    return out


def pairs() -> str:
    ps = [(1, "a"), (2, "b")]
    out = ""
    for n, name in ps:
        ps = [(9, "z")]
        out += str(n) + name
    return out


def a_set() -> int:
    q = {1, 2, 3}
    total = 0
    for v in q:
        q = {9}
        total += v
    return total


print(replaced(), appended(), appended_then_replaced(), same_name(), text(), in_place())
print(levels([[1, 2], [], []]), numbered(), keyed(), pairs(), a_set())
