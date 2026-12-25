class A:
    @staticmethod
    def go(n: int) -> int:
        return n

    @classmethod
    def opt(cls, n: int = 1, *, text: str = "a") -> str:
        return text * n


class B(A):
    @staticmethod
    def go(n: int, more: int = 2) -> int:
        return n + more

    @classmethod
    def opt(cls, n: int = 3, *, text: str = "b") -> str:
        return text * n + "!"


class C(B):
    pass


class D(A):
    def go(self, n: int) -> int:
        return -n


def run(a: A) -> str:
    return f"{a.go(1)} {a.opt()} {a.opt(2)} {a.opt(text='z')}"


for item in [A(), B(), C(), D()]:
    print(run(item))
