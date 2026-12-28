import asyncio
from dataclasses import dataclass


log: list[str] = []


@dataclass
class Job:
    name: str
    turns: int


class Queue:
    def __init__(self) -> None:
        self.items: list[str] = []

    async def put(self, item: str) -> None:
        await asyncio.sleep(0)
        self.items.append(item)

    async def take(self) -> str:
        while not self.items:
            await asyncio.sleep(0)
        return self.items.pop(0)


async def worker(name: str, source: Queue, out: list[str]) -> int:
    count = 0
    while True:
        item = await source.take()
        if item == "stop":
            break
        out.append(f"{name}:{item}")
        count += 1
    return count


async def feed(source: Queue) -> None:
    for item in ["a", "b", "c", "d", "stop", "stop"]:
        await source.put(item)


async def run_all(jobs: list[Job]) -> dict[str, int]:
    async def one(job: Job) -> tuple[str, int]:
        await asyncio.sleep(job.turns / 1000)
        return job.name, job.turns

    return dict(await asyncio.gather(*[one(job) for job in jobs]))


async def fib(n: int) -> int:
    if n < 2:
        return n
    a, b = await asyncio.gather(fib(n - 1), fib(n - 2))
    return a + b


async def at(delay: float, tag: str) -> None:
    await asyncio.sleep(delay)
    log.append(tag)


async def loop_with_retry() -> int:
    tries = 0
    while True:
        try:
            tries += 1
            await asyncio.sleep(0)
            if tries < 3:
                raise OSError(tries)
            break
        except OSError as e:
            print("retry", e)
            continue
        finally:
            print("finally", tries)
    return tries


async def twice() -> None:
    c = at(0, "once")
    await c
    try:
        await c
    except RuntimeError as e:
        print(e)


async def shared() -> None:
    t = asyncio.create_task(at(0.01, "shared"))
    await asyncio.gather(t, t)
    await t
    print(log)


async def main() -> int:
    source = Queue()
    out: list[str] = []
    counts = await asyncio.gather(worker("x", source, out), worker("y", source, out), feed(source))
    print(counts[0] + counts[1], out)
    print(await run_all([Job("j", 3), Job("k", 1), Job("l", 2)]))
    print(await fib(8))
    await asyncio.gather(at(0.03, "c"), at(0.01, "a"), at(0.02, "b"), at(0, "now"))
    print(log)
    print(await loop_with_retry())
    await twice()
    await shared()
    return 7


print(asyncio.run(main()))
print(asyncio.run(main()))
