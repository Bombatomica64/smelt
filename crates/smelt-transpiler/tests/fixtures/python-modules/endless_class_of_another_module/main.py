from nests import Nest


class Named(Nest[str]):
    def shout(self) -> str:
        return self.value.upper()


def lifted(nest: Nest[int]) -> Nest[list[int]]:
    return nest.under or Nest([nest.value])


nest = Nest(1, Nest([2, 3]))
print(nest.value + 1, lifted(nest).value[1] + 1, lifted(Nest.of(5)).value)
print(Named("n").shout(), Named("m").under is None)
