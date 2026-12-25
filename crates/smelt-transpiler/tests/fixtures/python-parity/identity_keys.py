class Plain:
    def __init__(self, x: int) -> None:
        self.x = x


a, b = Plain(1), Plain(1)
names: dict[Plain, str] = {a: "a", b: "b"}
names[a] = "again"
print(names[a], names[b], len(names), Plain(1) in names, a in names)
for key, value in names.items():
    print(key.x, value)
seen = {a, b, a}
print(len(seen), a in seen, Plain(1) in seen)
seen.discard(a)
print(len(seen), a in seen)
