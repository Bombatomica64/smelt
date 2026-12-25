def grown(start: float) -> tuple[float, float]:
    return (start, start + 2)


def width(span: tuple[float, float]) -> float:
    return span[1] - span[0]
