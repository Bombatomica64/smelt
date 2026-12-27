
class Deep:
    depth: int = 0

    def __enter__(self) -> int:
        self.depth += 1
        return self.depth

    def __exit__(self, kind: type[ValueError] | None, value: Exception | None, tb: object) -> bool:
        self.depth -= 1
        return kind is not None


class Deeper(Deep):
    def __exit__(self, kind: type[ValueError] | None, value: Exception | None, tb: object) -> bool:
        print("deeper", kind)
        return super().__exit__(kind, value, tb)


def nest(d: Deep, n: int) -> int:
    with d as depth:
        if n == 0:
            raise ValueError(depth)
        nest(d, n - 1)
        return depth
    return -d.depth


d = Deeper()
print(nest(d, 3), d.depth)
pairs: list[Deep] = [Deep(), Deeper()]
for p in pairs:
    with p as x:
        print(x)
        value: int | None = x
        if value is not None:
            raise ValueError
    print(value, x, p.depth)


