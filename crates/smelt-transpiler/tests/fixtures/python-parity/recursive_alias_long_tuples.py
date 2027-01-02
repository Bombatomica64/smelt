# A chain of tuples 200,000 links long is built, walked and freed.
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


print(length(chain(200_000)))
long = chain(200_000)
print(long is not None and long[0], length(long))
long = None
print(length(long))

kept = chain(200_000)
print(length(kept), kept is not None and kept[0])
