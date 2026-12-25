class Base:
    count = 0
    names: list[str] = []

    @classmethod
    def add(cls, n: int) -> int:
        cls.count += n
        return cls.count

    @classmethod
    def reset(cls) -> None:
        cls.count = 0
