import levels
from keep import Shelf, pick
from levels import Color, Lamp, Machine, lamp, told
from levels import Color as Paint
from levels import Machine as Engine
from levels import told as say


class Other:
    class State:
        pass


def main() -> None:
    print(told(Machine.State.IDLE), told(4), levels.told(levels.Machine.State.BUSY))
    print(
        Machine(Machine.State.BUSY).busy(),
        Machine(2).busy(),
        Machine(Machine.State.IDLE).state,
    )
    shelf = Shelf(Color.RED)
    print(shelf, isinstance(pick(shelf, False), Color))
    shelf.put(Color.RED)
    print(
        shelf,
        isinstance(pick(shelf, True), Color),
        isinstance(pick(shelf, False), Color),
        pick(shelf, True).upper(),
    )
    names = shelf.names
    names.append("last")
    levels.paint(names)
    print(shelf.names, len(names), levels.PAINTED)
    print(
        isinstance(shelf.first, levels.Color),
        repr(shelf.first),
        shelf.first + "!",
        isinstance(Other.State(), Other.State),
    )
    print(say(Engine.State.BUSY), say(3), lamp(Lamp.State.ON), lamp("on"))
    print(
        Lamp(Lamp.State.ON).lit(),
        Lamp("on").lit(),
        Lamp("on").first,
        Shelf(Paint.RED).first,
    )


main()
