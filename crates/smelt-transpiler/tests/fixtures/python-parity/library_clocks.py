import time
from time import perf_counter


def fixed() -> float:
    return 17.0


def read(clock=time.time) -> float:
    return clock()


class Timer:
    def __init__(self, clock=time.monotonic):
        self.clock = clock

    def now(self) -> float:
        return self.clock()


start = perf_counter()
print(time.time() > 0.0, read() > 0.0, read(fixed))
timer = Timer()
before = timer.now()
print(timer.now() >= before, perf_counter() >= start)
print(Timer(fixed).now())
