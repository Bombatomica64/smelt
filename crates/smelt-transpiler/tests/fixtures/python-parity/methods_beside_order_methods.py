"""Every method of a class is there, however many the compiler adds to it.

The class below gets a method per order that chooses which operand to ask.
"""


class Track:
    def describe(self) -> str:
        return "a track"

    def length(self) -> int:
        return 3

    def __lt__(self, other: "Track") -> bool:
        print("Track.lt")
        return True

    def __gt__(self, other: "Track") -> bool:
        print("Track.gt")
        return False

    def side(self) -> str:
        return "left"


class Single(Track):
    def __gt__(self, other: Track) -> bool:
        print("Single.gt")
        return False


class Pair:
    def first(self) -> str:
        return "one"

    def __lt__(self, other: "Pair") -> bool:
        return True

    def __le__(self, other: "Pair") -> bool:
        return True

    def __gt__(self, other: "Pair") -> bool:
        return False

    def __ge__(self, other: "Pair") -> bool:
        return False


class Double(Pair):
    def __gt__(self, other: Pair) -> bool:
        return True

    def __ge__(self, other: Pair) -> bool:
        return True


def main() -> None:
    track: Track = Track()
    single: Track = Single()
    print(track.describe(), track.length(), track.side())
    print(
        single.describe(),
        single.length(),
        track < single,
        single < track,
        track > single,
    )
    pair: Pair = Pair()
    double: Pair = Double()
    print(pair.first(), double.first(), pair < double, pair <= double, double < pair)


main()
