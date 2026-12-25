from dataclasses import dataclass


@dataclass(frozen=True)
class Pos:
    x: int
    y: int


@dataclass(frozen=True)
class Cell:
    at: Pos
    tag: str | None = None


grid: dict[Pos, str] = {Pos(0, 0): "start"}
grid[Pos(0, 0)] = "s"
grid[Pos(1, 0)] = "t"
print(len(grid), grid[Pos(1, 0)], Pos(2, 2) in grid, grid.get(Pos(0, 0)))
visited = {Pos(0, 0), Pos(0, 0), Pos(0, 1)}
visited.add(Pos(0, 1))
print(len(visited), Pos(0, 1) in visited)
cells = {Cell(Pos(0, 0)), Cell(Pos(0, 0), "a"), Cell(Pos(0, 0))}
print(len(cells))
pairs: dict[tuple[Pos, int], int] = {(Pos(0, 0), 1): 5}
print(pairs[(Pos(0, 0), 1)])
