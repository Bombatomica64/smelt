class Handler:
    @classmethod
    def label(cls) -> str:
        return "handler"

    @staticmethod
    def level() -> int:
        return 1

    def show(self) -> str:
        return self.label()


class Twice(Handler):
    @classmethod
    def label(cls) -> str:
        return "twice"

    @staticmethod
    def level() -> int:
        return 2


items: list[Handler] = [Handler(), Twice()]
for item in items:
    print(item.label(), item.level(), item.show())
