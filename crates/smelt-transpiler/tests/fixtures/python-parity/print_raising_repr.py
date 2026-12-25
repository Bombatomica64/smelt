class Broken:
    def __repr__(self) -> str:
        raise ValueError("no text")


for i in range(100):
    print("line", i)
print([Broken()])
