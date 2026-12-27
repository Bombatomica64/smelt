import lib
import lib as again
from lib import Tall, built

# This module's own, not the class `lib.Low`.
Low = 4


def value[T: lib.Item](of: type[T]) -> int:
    return of(6).doubled()


def here[T: lib.Item](of: type[T], other: T) -> list[T]:
    return [other, of(6)]


print(lib.made(lib.Item), lib.made(lib.Tall), lib.made(Tall), again.made(again.Item))
print(built(lib.Tall, 4).doubled(), lib.built(lib.Item, 5).doubled())
print(here(lib.Item, lib.Item(6))[1].doubled(), here(lib.Tall, Tall(1))[1].doubled())
print(value(lib.Low), Low, value(lib.Tall))
