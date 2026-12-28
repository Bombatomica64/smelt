import asyncio


async def step(tag: str, turns: int) -> str:
    print(tag, "starts")
    for n in range(turns):
        await asyncio.sleep(0)
        print(tag, n)
    print(tag, "ends")
    return tag


async def quick(tag: str) -> str:
    print("quick", tag)
    return tag


async def main() -> None:
    stored = step("stored", 1)
    print("before stored")
    print(await stored)
    task = asyncio.create_task(step("task", 2))
    print("made task")
    await quick("a")
    print("still not started")
    await asyncio.sleep(0)
    print("after one turn")
    print(await task)
    other = asyncio.create_task(step("other", 0))
    await asyncio.sleep(0)
    third = asyncio.create_task(step("third", 0))
    print(await other, "done already, no turn taken")
    print(await third)
    for got in await asyncio.gather(step("x", 1), step("y", 2), step("z", 0)):
        print(got)
    gathered = asyncio.gather(step("p", 1), step("q", 0))
    print("gather made")
    await asyncio.sleep(0)
    print("main goes on")
    await gathered
    left = asyncio.create_task(step("left", 5))
    await asyncio.sleep(0)
    print("main ends")


asyncio.run(main())
print("over")
