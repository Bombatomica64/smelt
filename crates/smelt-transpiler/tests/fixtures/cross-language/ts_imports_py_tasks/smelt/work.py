import asyncio


async def slow(tag: str) -> str:
    try:
        await asyncio.sleep(10)
    except asyncio.CancelledError:
        print(tag, "is cancelled")
        raise
    return tag


async def limited(tag: str) -> str:
    try:
        return await asyncio.wait_for(slow(tag), 0.01)
    except TimeoutError as e:
        return f"{tag} timed out during {e.__context__!r}"


async def both(left: float, right: float) -> float:
    async def half(value: float) -> float:
        await asyncio.sleep(0)
        return value / 2

    first, second = await asyncio.gather(half(left), half(right))
    return first + second


async def failing(tag: str) -> str:
    try:
        raise KeyError(tag)
    except KeyError:
        await asyncio.sleep(0)
        raise ValueError(tag)
