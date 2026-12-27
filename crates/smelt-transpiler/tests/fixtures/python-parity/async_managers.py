import asyncio


class A:
    def __init__(self, n: int, end: bool) -> None:
        self.n = n
        self.end = end

    async def __aenter__(self) -> int:
        await asyncio.sleep(0)
        print("in", self.n)
        return self.n

    async def __aexit__(self, kind: type[BaseException] | None, value: BaseException | None, tb: object) -> bool:
        await asyncio.sleep(0)
        print("out", self.n, kind.__name__ if kind else None, value)
        return self.end


async def run(n: int) -> int:
    async with A(n, False) as one, A(n + 1, True) as two:
        if n == 2:
            raise ValueError("two")
        for i in range(3):
            async with A(10 + i, False):
                if i == 1:
                    break
        return one + two
    return -1


async def main() -> None:
    print(await run(0))
    print(await run(2))
    try:
        async with A(7, False):
            raise KeyError("seven")
    except KeyError as e:
        print("caught", e)


asyncio.run(main())
