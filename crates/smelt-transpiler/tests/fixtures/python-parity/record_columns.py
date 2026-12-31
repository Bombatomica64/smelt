from dataclasses import dataclass


# @columns
@dataclass
class Reading:
    station: int
    rain: float
    wind: float
    note: str
    gust: float


def readings(count: int) -> list[Reading]:
    out: list[Reading] = []
    for i in range(count):
        out.append(Reading(i % 3, i * 1.5, float((i * 7) % 10), f"n{i}", 0.0))
    return out


def rain(all: list[Reading]) -> float:
    total = 0.0
    for one in all:
        total += one.rain
    return total


def hottest(all: list[Reading]) -> float:
    best = -1.0
    for one in all:
        if one.wind > best:
            best = one.wind
    return best


# The loops read the cost alone.
# @columns
@dataclass(frozen=True)
class Step:
    at: int
    cost: float
    label: str
    next: int


all = readings(7)
print(rain(all), hottest(all), len(all))
print(sum(one.rain for one in all), [one.note for one in all if one.wind > 4])
steps = [Step(i, i * 2.0, f"s{i}", i + 1) for i in range(5)]
print(sum(step.cost for step in steps), len(steps))
print(max(step.at for step in steps), steps[1].label)
try:
    print(steps[-1].label, steps[9].label)
except IndexError as error:
    print(error)
