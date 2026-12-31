import json


class Tagged(dict):
    pass


class Marked(Tagged):
    pass


class Plain(object):
    pass


class Custom(dict):
    def __repr__(self) -> str:
        return "custom"


def passthrough(x: object) -> object:
    return x


values = {"a": 42}
tagged = Tagged(values)
values["a"] = 9
print(tagged["a"], tagged.get("a"), len(tagged), tagged, isinstance(tagged, dict))
empty = Tagged()
empty["b"] = 17
print(empty, tagged, type(tagged).__name__)
print(isinstance(Marked(), dict), isinstance(Plain(), dict))
print("b" in empty, "c" in empty, empty.get("none", 7))
print(Custom(), Tagged(json.loads('{"count": 2}')))
print(isinstance(passthrough(tagged), dict))
