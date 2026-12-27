import asyncio


def chain(e: BaseException | None) -> str:
    out: list[str] = []
    while e is not None:
        out.append(repr(e))
        e = e.__context__
    return " <- ".join(out)


async def slow(tag: str) -> str:
    print(tag, "starts")
    try:
        await asyncio.sleep(10)
        print("never")
    except asyncio.CancelledError as e:
        print(tag, "cancelled", chain(e))
        raise
    finally:
        print(tag, "cleans up")
        await asyncio.sleep(0)
        print(tag, "cleaned")
    return tag


async def stubborn(tag: str) -> str:
    try:
        await asyncio.sleep(10)
    except asyncio.CancelledError:
        print(tag, "stays")
    return tag


async def breaks(tag: str) -> str:
    try:
        await asyncio.sleep(10)
    except asyncio.CancelledError:
        raise ValueError(tag)
    return tag


async def quick(tag: str) -> str:
    await asyncio.sleep(0)
    return tag


class Lock:
    async def __aenter__(self) -> None:
        print("lock")

    async def __aexit__(self, kind: type[BaseException] | None, value: BaseException | None, tb: object) -> None:
        print("unlock", repr(value))


async def locked() -> None:
    async with Lock():
        await asyncio.sleep(10)


async def outer(tag: str) -> str:
    try:
        return await slow(tag)
    finally:
        print(tag, "outer cleans up")


async def main() -> None:
    try:
        await asyncio.wait_for(slow("a"), 0.01)
    except asyncio.TimeoutError as e:
        print("timeout", chain(e))
    try:
        await asyncio.wait_for(outer("b"), timeout=0.01)
    except TimeoutError as e:
        print("timeout", chain(e))
    print(await asyncio.wait_for(stubborn("c"), 0.01))
    try:
        await asyncio.wait_for(breaks("d"), 0.01)
    except ValueError as e:
        print("broke", chain(e))
    try:
        await asyncio.wait_for(locked(), 0.01)
    except TimeoutError as e:
        print("timeout", chain(e))
    print(await asyncio.wait_for(quick("e"), None))
    print(await asyncio.wait_for(quick("f"), 0.02))
    await asyncio.sleep(0.04)
    print("a timeout that is over cancels nothing")
    try:
        await asyncio.wait_for(quick("g"), 0)
    except TimeoutError as e:
        print("zero", chain(e))
    try:
        raise KeyError("H")
    except KeyError:
        try:
            await asyncio.wait_for(slow("h"), 0.01)
        except TimeoutError as e:
            print("timeout", chain(e))
    task = asyncio.create_task(slow("i"))
    await asyncio.sleep(0)
    try:
        await asyncio.wait_for(task, 0.01)
    except TimeoutError as e:
        print("timeout", chain(e))
    try:
        await asyncio.wait_for(asyncio.gather(slow("j"), slow("k")), 0.01)
    except TimeoutError as e:
        print("timeout", chain(e))
    left = asyncio.create_task(slow("left"))
    await asyncio.sleep(0)
    print("main ends")


asyncio.run(main())
print("over")
