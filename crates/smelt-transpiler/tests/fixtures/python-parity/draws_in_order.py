import random


# A draw keeps its place among the draws and the seeds around it, and a field read
# before it keeps its value.
class Source:
    def __init__(self) -> None:
        self.n = 1
        self.state = 5

    def seed(self, state: int) -> int:
        self.state = state
        return state

    def draw(self) -> int:
        self.n += 1
        self.state = self.state * 16807 % 2147483647
        return self.state

    def pick(self, items: list[str]) -> str:
        return items[self.draw() % len(items)]


o = Source()
print(o.n, o.draw(), o.seed(5), o.draw(), o.n)
print([o.draw(), o.seed(7), o.draw()], o.pick(["a", "b", "c"]), o.n)
o.draw()
unread = o.draw()
print(o.state, o.pick(["a", "b", "c", "d", "e"]), o.state)
print({"first": o.draw(), "again": o.seed(5), "last": o.draw()})
# The language's own generator, by what every answer of it has.
draws = [random.random(), random.random(), random.random()]
print(len(set(draws)), all(0 <= value < 1 for value in draws))
print(random.choice([4]), random.choice(["a", "b"]) in ["a", "b"], 1 <= random.randint(1, 3) <= 3)
