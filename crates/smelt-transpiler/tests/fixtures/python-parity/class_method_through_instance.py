class Handler:
    def __init__(self) -> None:
        print("made")

    @staticmethod
    def level() -> int:
        return 1

    @classmethod
    def label(cls) -> str:
        return "handler"


class Quiet(Handler):
    pass


def make() -> Handler:
    print("make")
    return Quiet()


print(make().level())
print(make().label())
print(Quiet().level(), Quiet().label())
