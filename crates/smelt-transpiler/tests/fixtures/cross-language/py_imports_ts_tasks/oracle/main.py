import asyncio

from work import failing, later


async def main() -> None:
    print(await asyncio.gather(later("a", 20), later("b", 5), later("c", 10)))
    try:
        await asyncio.wait_for(later("slow", 500), 0.02)
    except TimeoutError:
        print("timed out")
    print(await asyncio.wait_for(later("quick", 1), 5))
    task = asyncio.create_task(later("task", 5))
    await asyncio.sleep(0.02)
    print(await task)
    for got in await asyncio.gather(failing("one"), later("two", 1), return_exceptions=True):
        print("error" if isinstance(got, Exception) else got)
    try:
        raise KeyError("held")
    except KeyError:
        try:
            await failing("three")
        except Exception as e:
            print(e, "during", repr(e.__context__))


asyncio.run(main())
