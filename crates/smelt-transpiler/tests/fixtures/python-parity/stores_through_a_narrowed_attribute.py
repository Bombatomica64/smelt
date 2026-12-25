class S:
    def __init__(self) -> None:
        self.names: dict[str, int] | None = None
        self.rows: list[int] | None = None

    def put(self, k: str) -> None:
        if self.names is None:
            return
        self.names[k] = 1
        self.names["n"] = self.names.get("n", 0) + 1

    def row(self) -> None:
        if self.rows is not None:
            self.rows[0] = 5
            self.rows[0] += 2


s = S()
s.names = {}
s.rows = [1]
s.put("a")
s.row()
print(s.names, s.rows)
