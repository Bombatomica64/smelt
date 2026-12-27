import asyncio


async def later(tag: str, ms: float) -> str:
    await asyncio.sleep(ms / 1000)
    return tag


async def failing(tag: str) -> str:
    await asyncio.sleep(0)
    raise Exception(tag)
