class Version:
    def __init__(self, major: int, minor: int) -> None:
        self.major = major
        self.minor = minor

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Version) and self.major == other.major

    def __hash__(self) -> int:
        return hash(self.major)


names: dict[Version, str] = {Version(1, 0): "one"}
print(Version(1, 5) in names, names[Version(1, 7)])
names[Version(1, 9)] = "uno"
print(len(names), names[Version(1, 0)])
seen = {Version(2, 0), Version(2, 1), Version(3, 0)}
print(len(seen), Version(3, 9) in seen)
