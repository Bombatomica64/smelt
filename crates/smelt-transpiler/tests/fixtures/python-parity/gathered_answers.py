import asyncio


async def ok(tag: str, turns: int) -> str:
    for _ in range(turns):
        await asyncio.sleep(0)
    print("ok", tag)
    return tag


async def number(n: int) -> int:
    await asyncio.sleep(0)
    return n


async def bad(tag: str, turns: int) -> str:
    for _ in range(turns):
        await asyncio.sleep(0)
    print("bad", tag)
    raise ValueError(tag)


async def nothing() -> None:
    await asyncio.sleep(0)


async def main() -> None:
    for got in await asyncio.gather(ok("a", 2), bad("b", 1), ok("c", 0), return_exceptions=True):
        if isinstance(got, BaseException):
            print("error", repr(got))
        else:
            print("value", got)
    left, right = await asyncio.gather(ok("d", 1), number(4))
    print(left, right + 1)
    jobs = [ok(str(n), 3 - n) for n in range(3)]
    print(await asyncio.gather(*jobs))
    failing = [bad("x", 1), ok("y", 2), bad("z", 0)]
    kept = await asyncio.gather(*failing, return_exceptions=True)
    print([repr(k) for k in kept])
    try:
        await asyncio.gather(bad("first", 1), ok("later", 3), bad("second", 2))
    except ValueError as e:
        print("caught", e)
    await asyncio.sleep(0)
    await asyncio.sleep(0)
    await asyncio.sleep(0)
    print(await asyncio.gather(nothing(), nothing()))
    tasks = [asyncio.create_task(ok(t, 1)) for t in "pq"]
    print(await asyncio.gather(*tasks, return_exceptions=False))
    a, b = await asyncio.gather(number(1), bad("m", 0), return_exceptions=True)
    print(a, repr(b))


asyncio.run(main())
