class A:
    __hash__ = int.__hash__


class B:
    __hash__ = str.__hash__

    def __eq__(self, other: object) -> bool:
        return True


class C:
    __hash__ = ValueError.__hash__

    def __eq__(self, other: object) -> bool:
        return self is other


class D(A):
    pass


a = A()
b: object = B()
c = C()
try:
    print(hash(a))
except TypeError as error:
    print(error)
try:
    print(hash(b))
except TypeError as error:
    print(error)
try:
    print(hash(D()))
except TypeError as error:
    print(error)
try:
    print({a: 1})
except TypeError:
    print("no key")
try:
    print(b in {"x"})
except TypeError:
    print("no member")
print({c: 1}[c], hash(c) == hash(c), c in {C()})
