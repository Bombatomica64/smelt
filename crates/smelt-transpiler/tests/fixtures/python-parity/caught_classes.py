import asyncio


class OutOfStock(Exception):
    def __init__(self, item: str, left: int) -> None:
        super().__init__(item, left)
        self.left = left


class Broken:
    def __str__(self) -> str:
        raise ValueError("no text")


class Shelf:
    def __repr__(self) -> str:
        raise OutOfStock("screws", 3)


def show() -> None:
    try:
        print(Broken())
    except KeyError as error:
        print("wrong clause", error)


async def show_later() -> None:
    await asyncio.sleep(0)
    print(Broken(), "later")


async def raise_later() -> None:
    await asyncio.sleep(0)
    raise OutOfStock("bolts", 0)


async def main() -> None:
    try:
        await raise_later()
    except KeyError as error:
        print("wrong clause", error)
    except OutOfStock as error:
        print("awaited", type(error).__name__, error, error.left)
    try:
        await show_later()
    except KeyError as error:
        print("wrong clause", error)
    except ValueError as error:
        print("awaited", type(error).__name__, error)


try:
    show()
except ValueError as error:
    print(type(error).__name__, error)
try:
    print([Shelf()])
except OutOfStock as error:
    print(type(error).__name__, error, error.left)
asyncio.run(main())
