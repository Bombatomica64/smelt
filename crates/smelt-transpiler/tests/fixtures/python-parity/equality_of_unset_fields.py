from dataclasses import dataclass, field


@dataclass
class Job:
    name: str
    size: int = field(init=False)


@dataclass
class Named(Job):
    extra: int = 0


def make(name: str, size: int | None) -> Job:
    job = Job(name)
    if size is not None:
        job.size = size
    return job


a, b, c = make("a", 1), make("a", None), make("b", None)
print(a == make("a", 1), a == make("a", 2), a == c, b == b, b in [b])
for other in [b, make("a", None)]:
    try:
        print(b == other)
    except AttributeError as error:
        print("direct", error)
    try:
        print(other in [b])
    except AttributeError as error:
        print("in", error)
    try:
        print([b] == [other])
    except AttributeError as error:
        print("list", error)
n: Job = Named("a")
print(n == a, n == n)
