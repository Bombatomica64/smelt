class Entry:
    def __init__(self, value):
        self.value = value


class Scale:
    def __init__(self, value, *, step=2):
        self.value = value
        self.step = step
        self.scaled = value * step
        self.half = value / 2

    def add(self, n):
        return self.value + n * self.step


def build(value: str) -> Entry:
    return Entry(value)


print(build("hello").value, Entry(value="world").value)
print(Scale(3).add(4), Scale(2, step=3).add(5))
print(Scale(5).scaled, Scale(5).half)
