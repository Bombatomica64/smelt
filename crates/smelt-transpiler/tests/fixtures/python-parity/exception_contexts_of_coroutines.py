import asyncio


def chain(e: BaseException | None) -> str:
    out: list[str] = []
    while e is not None:
        out.append(repr(e))
        e = e.__context__
    return " <- ".join(out)


async def inner(tag: str) -> str:
    await asyncio.sleep(0)
    try:
        await asyncio.sleep(0)
        raise ValueError(tag)
    except ValueError as e:
        await asyncio.sleep(0)
        return chain(e)


async def fails(tag: str) -> None:
    await asyncio.sleep(0)
    try:
        raise KeyError(tag)
    except KeyError:
        await asyncio.sleep(0)
        raise ValueError(tag)


class CM:
    async def __aenter__(self) -> None:
        await asyncio.sleep(0)

    async def __aexit__(self, kind: object, value: object, tb: object) -> bool:
        await asyncio.sleep(0)
        print("exit", await inner("exit"))
        return True


async def main() -> None:
    print(await inner("alone"))
    try:
        raise RuntimeError("H")
    except RuntimeError:
        await asyncio.sleep(0)
        print(await inner("awaited"))
        try:
            await fails("failed")
        except ValueError as e:
            print(chain(e))
            print(await inner("nested"))
        async with CM():
            raise LookupError("body")
        print(await inner("after"))
    print(await inner("alone again"))


asyncio.run(main())
