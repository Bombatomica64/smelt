from base import Base, calls, tally

count: int = 50


def twice(n: int) -> int:
    return 0


class Sub(Base):
    def dump(self) -> str:
        return "sub " + super().dump()


print(Sub.parse("4").dump(), Base.parse("4").dump(), tally(), count, twice(3))
try:
    Sub.parse("")
except Exception as error:
    print(error)
print(calls)
