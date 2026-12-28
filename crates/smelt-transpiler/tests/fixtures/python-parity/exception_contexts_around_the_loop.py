import asyncio


def chain(e: BaseException | None) -> str:
    out: list[str] = []
    while e is not None:
        out.append(repr(e))
        e = e.__context__
    return " <- ".join(out)


async def bad(turns: int, runtime: bool) -> int:
    for _ in range(turns):
        await asyncio.sleep(0)
    if runtime:
        return [1, 2][turns + 2]
    raise ValueError("bad")


async def hop(turns: int, runtime: bool) -> int:
    return await bad(turns, runtime)


async def sees() -> None:
    try:
        await asyncio.sleep(1)
    except asyncio.CancelledError as e:
        print("cancelled", chain(e))
        raise


async def busy() -> None:
    try:
        while True:
            await asyncio.sleep(0)
    except asyncio.CancelledError as e:
        print("busy", chain(e))
        raise


async def main() -> None:
    try:
        await asyncio.wait_for(busy(), 0.01)
    except TimeoutError as e:
        print("busy", chain(e))
    for runtime in (False, True):
        for turns in (0, 2):
            for late in (False, True):
                task = asyncio.create_task(hop(turns, runtime))
                if late:
                    for _ in range(4):
                        await asyncio.sleep(0)
                try:
                    await task
                except Exception as e:
                    print("free", runtime, turns, late, chain(e))
                try:
                    raise KeyError("H")
                except KeyError:
                    try:
                        await task
                    except Exception as e:
                        print("again", chain(e))
                    try:
                        await asyncio.create_task(hop(turns, runtime))
                    except Exception as e:
                        print("handler", chain(e))
                    try:
                        await hop(turns, runtime)
                    except Exception as e:
                        print("direct", chain(e))
    first = asyncio.create_task(hop(1, False))
    second = asyncio.create_task(hop(0, False))
    try:
        await first
    except ValueError as e:
        print("first", chain(e))
    try:
        await second
    except ValueError as e:
        print("second", chain(e))
    try:
        await asyncio.wait_for(sees(), 0.01)
    except TimeoutError as e:
        print("timeout", chain(e))
    for got in await asyncio.gather(hop(0, True), hop(1, False), return_exceptions=True):
        if isinstance(got, Exception):
            print("kept", chain(got))


asyncio.run(main())
try:
    raise RuntimeError("module")
except RuntimeError:
    asyncio.run(main())
