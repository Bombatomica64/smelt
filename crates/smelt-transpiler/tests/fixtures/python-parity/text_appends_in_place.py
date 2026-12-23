# Every place a text append writes, and everyone who may still hold the old
# text: a copy taken before must never change.


class Writer:
    text: str

    def __init__(self, text: str) -> None:
        self.text = text

    def reset(self) -> str:
        self.text = "reset"
        return "x"

    def add(self, piece: str) -> None:
        self.text += piece

    def add_reset(self) -> None:
        self.text += self.reset()

    def double(self) -> None:
        self.text += self.text

    def add_from(self, other: "Writer") -> None:
        self.text += other.text

    def chain(self, piece: str) -> None:
        self.text = self.text + piece + "!" + piece


writer = Writer("é")
writer.add("a")
early = writer.text
writer.add("b")
print(early, writer.text)
writer.double()
writer.add_from(writer)
print(writer.text, early)
writer.add_reset()
writer.chain("c")
print(writer.text, len(writer.text))


def collect(count: int) -> str:
    total = ""

    def push(piece: str) -> str:
        nonlocal total
        old = total
        total += piece
        total += total
        return old

    for index in range(count):
        total += push(str(index))
    return total


print(collect(3))

out = ""


def emit(piece: str) -> str:
    global out
    out += piece
    return piece


emit("m")
snapshot = out
emit("n")
out += out
out += emit("o")
out = out + "p" + out
print(snapshot, out)
