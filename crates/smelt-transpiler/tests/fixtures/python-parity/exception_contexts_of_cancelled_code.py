import asyncio


def chain(e: BaseException | None) -> str:
    out: list[str] = []
    while e is not None:
        out.append(repr(e))
        e = e.__context__
    return " <- ".join(out)


async def cleans(tag: str, turns: int, again: bool) -> None:
    try:
        await asyncio.sleep(10)
    except asyncio.CancelledError as e:
        print(tag, chain(e))
        if again:
            raise
        raise ValueError(tag)
    finally:
        print(tag, "finally")
        for _ in range(turns):
            await asyncio.sleep(0)


async def between(tag: str, turns: int, again: bool) -> None:
    try:
        raise LookupError("between")
    except LookupError:
        await cleans(tag, turns, again)


async def handles(tag: str, turns: int, again: bool) -> None:
    try:
        raise KeyError("H")
    except KeyError:
        try:
            await between(tag, turns, again)
        except BaseException as e:
            print(tag, "caught", chain(e))


async def cancel(tag: str, turns: int, again: bool) -> None:
    try:
        raise OSError("waits")
    except OSError:
        try:
            await asyncio.wait_for(between(tag, turns, again), 0.01)
        except BaseException as e:
            print(tag, "timed out", chain(e))


async def gathered(tag: str, turns: int, again: bool) -> None:
    try:
        await asyncio.wait_for(asyncio.gather(handles(tag, turns, again)), 0.01)
    except TimeoutError as e:
        print(tag, "gathered", chain(e))


async def busy() -> None:
    try:
        while True:
            await asyncio.sleep(0)
    except asyncio.CancelledError as e:
        print("busy", chain(e))
        raise


async def busy_in_a_handler() -> None:
    try:
        raise KeyError("busy")
    except KeyError:
        try:
            await asyncio.wait_for(busy(), 0.01)
        except TimeoutError as e:
            print("busy", chain(e))


def held() -> None:
    kept = OSError("kept")
    try:
        raise kept
    except OSError as e:
        print(chain(e))
    try:
        raise KeyError("sync")
    except KeyError:
        try:
            raise kept
        except OSError as e:
            print(chain(e))
            try:
                raise TypeError("t")
            except TypeError as t:
                print(chain(t))
                try:
                    raise e
                except OSError as again:
                    print(chain(again))
                    print(chain(t))


async def main() -> None:
    for turns in (0, 1, 2):
        for again in (True, False):
            await cancel(f"{turns} {again}", turns, again)
            await gathered(f"{turns} {again}", turns, again)
    await busy_in_a_handler()
    held()


asyncio.run(main())
