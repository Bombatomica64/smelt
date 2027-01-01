# A chain of tuples 5,000 links long is built, walked and freed.
type Link = tuple[int, Link] | None


def chain(size: int) -> Link:
    link: Link = None
    for i in range(size):
        link = (i, link)
    return link


def length(link: Link) -> int:
    n = 0
    while link is not None:
        n += 1
        link = link[1]
    return n


print(length(chain(5_000)))
long = chain(5_000)
print(long is not None and long[0], length(long))
long = None
print(length(long))
