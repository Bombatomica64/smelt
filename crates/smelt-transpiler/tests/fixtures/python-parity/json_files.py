"""Decode the result of a single read, including binary streams."""

import json
from json import load
from tempfile import TemporaryDirectory
import os


class Reader:
    def __init__(self):
        self.calls = 0

    def read(self, size: int = -1, /) -> str:
        self.calls += 1
        return '[1, 2, 3]'


reader = Reader()
numbers: list[int] = load(fp=reader)
print(numbers, reader.calls)
with TemporaryDirectory() as folder:
    file = os.path.join(folder, "input.json")
    with open(file, "w") as out:
        out.write('{"count": 12345678901234567890123}')
    with open(file) as source:
        values: dict[str, int] = json.load(source)
        print(values["count"], repr(source.read()))
        try:
            load(source)
        except ValueError:
            print("empty input")
    with open(file, "rb") as binary:
        print(load(binary))

print(json.loads(s="true"))
