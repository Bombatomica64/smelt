class Tag:
    def __init__(self, text: str) -> None:
        self.text = text

    def __eq__(self, other: object) -> bool:
        if isinstance(other, Tag):
            return self.text.lower() == other.text.lower()
        if isinstance(other, str):
            return self.text.lower() == other.lower()
        return False


def find(tags: list[Tag], wanted: str) -> Tag | None:
    for tag in tags:
        if tag == wanted:
            return tag
    return None


tags = [Tag("One"), Tag("Two")]
one, two, none = find(tags, "ONE"), find(tags, "two"), find(tags, "three")
print(one == two, one == Tag("one"), none == one, none == None, one == None, none != two, one is tags[0], one is two, none is None)
print("one" == tags[0], tags[0] == "two", tags[0] != "one", 3 == tags[0])
mixed: list[Tag | str] = ["one", Tag("ONE"), Tag("two")]
for item in mixed:
    print(item == "one", item == tags[0], item != tags[1])
