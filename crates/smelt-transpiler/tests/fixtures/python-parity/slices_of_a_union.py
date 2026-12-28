def cut(value: str | list[int] | tuple[int, ...], n: int) -> None:
    print(value[n:], value[:-1], value[::2], value[::-1])


cut("hello", 2)
cut([1, 2, 3], 1)
cut((1, 2, 3), 1)
