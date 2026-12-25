class A:
    def __eq__(self, other: object) -> bool:
        print("A.eq", type(other).__name__)
        return True


class B(A):
    def __eq__(self, other: object) -> bool:
        print("B.eq", type(other).__name__)
        return False


class C(A):
    pass


a: object = A()
b: object = B()
c: object = C()
print(a == b)
print(b == a)
print(a == c)
print(c == a)
print(a != b)
print(a in [b], [a] == [b], [a].count(b))
ta = A()
tb: A = B()
print(ta == tb, tb == ta, ta in [tb])
number: object = 5
text: object = "five"
print(number == a, text == b, number != a, number in [a], [text] == [b])
