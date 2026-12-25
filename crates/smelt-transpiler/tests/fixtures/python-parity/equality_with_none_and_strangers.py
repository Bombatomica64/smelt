class Null:
    def __eq__(self, other: object) -> bool:
        return other is None or isinstance(other, Null)


class Any1:
    def __eq__(self, other: object) -> bool:
        return True


class Plain:
    pass


class Picky:
    def __eq__(self, other: object) -> bool:
        if isinstance(other, Picky):
            return True
        return NotImplemented


n, x, p, k = Null(), Any1(), Plain(), Picky()
print(n == None, None == n, n != None, x == p, p == x, p == k, k == p, k == x, x == k, k == 3, x == 3, 3 == x, n == p)
maybe: Null | None = n
print(maybe == None, maybe == n)
maybe = None
print(maybe == None, maybe == n)
