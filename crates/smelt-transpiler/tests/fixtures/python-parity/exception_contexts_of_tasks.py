import asyncio
from collections.abc import Awaitable, Coroutine


def chain(e: BaseException | None) -> str:
    out: list[str] = []
    while e is not None:
        out.append(repr(e))
        e = e.__context__
    return " <- ".join(out)


def seen(tag: str) -> str:
    try:
        raise ValueError(tag)
    except ValueError as e:
        return chain(e)


async def fails(tag: str, turns: int) -> int:
    for _ in range(turns):
        await asyncio.sleep(0)
    try:
        raise KeyError(tag)
    except KeyError:
        await asyncio.sleep(0)
        raise ValueError(tag)


async def plain(tag: str) -> int:
    await asyncio.sleep(0)
    raise LookupError(tag)


async def works(tag: str) -> str:
    first = seen(tag + "1")
    held = ""
    try:
        raise OSError(tag)
    except OSError:
        await asyncio.sleep(0)
        held = seen(tag + "2")
        await asyncio.sleep(0)
    return first + " | " + held + " | " + seen(tag + "3")


async def catches_inside() -> None:
    task = asyncio.create_task(fails("pending", 1))
    try:
        await task
    except ValueError as e:
        print("inside", chain(e), "/", seen("same step"))
        await asyncio.sleep(0)
        print("inside", seen("next step"))
    print("inside", seen("after"))


async def lets_out() -> None:
    task = asyncio.create_task(plain("out"))
    try:
        raise KeyError("own")
    except KeyError:
        await task


async def replaces() -> None:
    task = asyncio.create_task(plain("replaced"))
    try:
        await task
    except LookupError:
        raise OSError("new")


async def main() -> None:
    print("task", await asyncio.create_task(works("t")))
    both = await asyncio.gather(works("a"), works("b"))
    print(both[0])
    print(both[1])
    try:
        await asyncio.create_task(fails("free", 0))
    except ValueError as e:
        print("free", chain(e))
    try:
        raise RuntimeError("H")
    except RuntimeError:
        print("task", await asyncio.create_task(works("h")))
        stored = works("s")
        try:
            raise TypeError("nearer")
        except TypeError:
            print("stored", await stored)
        try:
            await asyncio.create_task(fails("pending", 0))
        except ValueError as e:
            print("pending", chain(e))
        done = asyncio.create_task(fails("done", 0))
        for _ in range(4):
            await asyncio.sleep(0)
        try:
            await done
        except ValueError as e:
            print("done", chain(e))
        try:
            await asyncio.gather(works("g"), fails("gathered", 0))
        except ValueError as e:
            print("gathered", chain(e))
        try:
            await fails("direct", 0)
        except ValueError as e:
            print("direct", chain(e))
        await catches_inside()
        try:
            await lets_out()
        except LookupError as e:
            print("out", chain(e))
        try:
            await replaces()
        except OSError as e:
            print("replaced", chain(e))
        try:
            print("wait_for", await asyncio.wait_for(works("w"), 5))
            await asyncio.wait_for(fails("waited", 0), 5)
        except ValueError as e:
            print("waited", chain(e))
        waiting = asyncio.create_task(fails("waited task", 0))
        try:
            await asyncio.wait_for(waiting, 5)
        except ValueError as e:
            print("waited", chain(e))
        kept = asyncio.create_task(plain("twice"))
        for _ in range(2):
            try:
                await kept
            except LookupError as e:
                print("twice", chain(e))


asyncio.run(main())
try:
    raise RuntimeError("module")
except RuntimeError:
    print("run", asyncio.run(works("r")))
    asyncio.run(catches_inside())
    try:
        asyncio.run(fails("run", 0))
    except ValueError as e:
        print("run", chain(e))
