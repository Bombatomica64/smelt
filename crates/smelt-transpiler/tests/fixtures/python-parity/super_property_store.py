class Sized:
    def __init__(self) -> None:
        self.kept = 0

    @property
    def size(self) -> int:
        return self.kept * 2

    @size.setter
    def size(self, value: int) -> None:
        self.kept = value


class Later(Sized):
    def __init__(self) -> None:
        super().__init__()
        self.size = 3


class Again(Later):
    def __init__(self, n: int) -> None:
        super().__init__()
        self.size = n


print(Sized().size, Later().size, Later().kept, Again(5).size)
