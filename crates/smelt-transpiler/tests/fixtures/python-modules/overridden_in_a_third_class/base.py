class Base:
    @classmethod
    def make(cls) -> str:
        return cls.__name__


class Mid(Base):
    @classmethod
    def make(cls) -> str:
        return "mid " + cls.__name__
