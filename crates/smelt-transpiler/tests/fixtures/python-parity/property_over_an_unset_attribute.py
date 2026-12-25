class Base:
    side: int | None

    def show(self) -> str:
        return f"side {self.side}"


class Given(Base):
    def __init__(self, value: int | None) -> None:
        self.kept = value

    @property
    def side(self) -> int | None:
        return self.kept

    @side.setter
    def side(self, value: int | None) -> None:
        self.kept = value


class Left(Base):
    pass


def read(base: Base) -> str:
    try:
        return str(base.side)
    except AttributeError as error:
        return str(error)


print(Given(None).side, Given(3).side)
print(read(Given(None)), read(Given(4)), Given(5).show(), Given(None).show())
print(read(Left()))
left = Left()
left.side = None
print(read(left), left.show())
given: Base = Given(1)
given.side = 8
print(read(given), given.show())
