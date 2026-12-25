class A:
    def kind(self, other: object) -> bool:
        return type(other) is type(self)

    def same(self, other: "A") -> bool:
        return self.__class__ == other.__class__


class B(A):
    pass


class C(B):
    pass


class D(A):
    pass


def one_of_two(x: A) -> str:
    return f"{isinstance(x, (B, D))} {isinstance(x, (C, D))} {type(x) is A}"


def exact(x: object) -> str:
    if type(x) is int:
        return "int"
    if type(x) == str:
        return "str"
    if type(x) is A:
        return "A"
    if type(x) is not B:
        return "other"
    return "B"


a: A = A()
b: A = B()
c: A = C()
print(a.kind(A()), a.kind(b), b.kind(B()), b.kind(c), a.kind(3), a.same(b), c.same(C()), b.same(c))
print(exact(1), exact(True), exact("x"), exact(a), exact(b), exact(c))
print(type(b) is A, type(b) is B, type(c) is B, C is type(c), type(a) != type(b))
print([one_of_two(x) for x in (a, b, c)], one_of_two(D()))
