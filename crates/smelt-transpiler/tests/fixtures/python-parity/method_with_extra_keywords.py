class Config:
    def __init__(self) -> None:
        self.values: dict[str, int] = {}

    def having(self, **more: int) -> "Config":
        found = more
        self.values.update(found)
        return self


print(Config().having(a=1, b=2).values)
