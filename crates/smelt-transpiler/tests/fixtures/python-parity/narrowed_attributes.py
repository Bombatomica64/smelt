class Config:
    def __init__(self) -> None:
        self.limit: int | None = None


class Store:
    def __init__(self) -> None:
        self.items: list[int] | None = None
        self.names: dict[str, int] | None = None
        self.config: Config | None = None
        self.count: int | None = None

    def add(self, x: int) -> None:
        if self.items is None:
            self.items = []
        self.items.append(x)
        if self.names is None:
            self.names = {}
        self.names[str(x)] = x
        if self.count is None:
            self.count = 0
        self.count += 1

    def get(self) -> Config:
        if self.config is None:
            self.config = Config()
            self.config.limit = 3
        return self.config

    def reset(self) -> str:
        if self.items is None:
            return "none"
        n = len(self.items)
        self.items = None
        return f"{n} {self.items} {self.items is None}"

    def loop(self) -> str:
        out = ""
        if self.count is None:
            self.count = 5
        for i in range(3):
            out += str(self.count) + ";"
            if self.count is not None and i == 0:
                self.count = None
            elif self.count is None:
                self.count = i
        return out


def alias(a: Config, b: Config) -> str:
    if a.limit is None:
        a.limit = 1
    b.limit = None
    return str(a.limit)


s = Store()
s.add(1)
s.add(2)
print(s.items, s.names, s.count, s.get().limit, s.get() is s.get(), s.loop(), s.reset(), s.reset())
c = Config()
print(alias(c, c), alias(c, Config()))
