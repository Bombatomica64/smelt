def norm(p: tuple[float, float]) -> float:
    return p[0] * p[0] + p[1] * p[1]


def corner() -> tuple[float, float]:
    return (3.0, 4.0)


def distinct() -> float:
    seen = {(1.0, 2.0), (1.0, 2.0), (2.0, 1.0)}
    names = {(1.0, 2.0): "a"}
    names[(1.0, 2.0)] = "b"
    same = (1.0, 2.0) == (1.0, 2.0)
    return float(len(seen) * 100 + len(names) * 10 + (1 if same else 0))
