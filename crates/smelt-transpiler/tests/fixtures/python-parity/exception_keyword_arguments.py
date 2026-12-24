"""Keywords of an exception constructor reach `__init__`; `args` keeps the positional ones."""


class Plain(Exception):
    def __init__(self, code: int, text: str = "t") -> None:
        self.code = code
        self.text = text


class Rooted(Exception):
    def __init__(self, code: int = 0, text: str = "t") -> None:
        super().__init__(text)
        self.code = code
        self.text = text


class Leaf(Rooted):
    def __init__(self, more: str) -> None:
        super().__init__(text=more, code=7)


class Made(Exception):
    def __init__(self, code: int = 1, text: str = "u") -> None:
        self.code = code
        self.text = text

    @classmethod
    def build(cls) -> "Made":
        return cls(text="built", code=3)


kept = Plain(text="kept", code=2)
rooted = Rooted(text="kept")


def show(which: int) -> None:
    try:
        if which == 0:
            raise Plain(1, text="z")
        if which == 1:
            raise Rooted(text="z")
        if which == 2:
            raise Leaf(more="leaf")
        raise Made.build()
    except Plain as e:
        print("plain", e.code, e.text, e.args)
    except Rooted as e:
        print("rooted", e.code, e.text, e)
    except Made as e:
        print("made", e.code, e.text, e.args)


for n in range(4):
    show(n)
print(kept.code, kept.text, kept.args, rooted.text, rooted.code)
