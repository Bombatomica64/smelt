from dataclasses import dataclass
from typing import Any
import asyncio
async def one() -> int:
    return 1
@dataclass
class F:
    f: "asyncio.Task[int]"
    n: int
async def main() -> None:
    f = asyncio.create_task(one())
    g = asyncio.create_task(one())
    a: Any = F(f, 1)
    b: Any = F(f, 1)
    c: Any = F(g, 1)
    print(a == a, a == b, a == c)
    print(await f, await g)
asyncio.run(main())
