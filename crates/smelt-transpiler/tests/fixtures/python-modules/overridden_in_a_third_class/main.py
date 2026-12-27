from base import Mid as Middle


class Sub(Middle):
    @classmethod
    def make(cls) -> str:
        return "sub " + cls.__name__


class Low(Sub):
    pass


print(Middle.make(), Sub.make(), Low.make())
