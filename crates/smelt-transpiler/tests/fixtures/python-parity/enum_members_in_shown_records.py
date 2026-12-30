"""The text of a dataclass and of a `NamedTuple` shows the member."""

from dataclasses import dataclass
from enum import StrEnum
from typing import NamedTuple


class Color(StrEnum):
    RED = "red"


@dataclass
class Job:
    color: str


class Row(NamedTuple):
    color: str


job = Job(Color.RED)
row = Row(Color.RED)
print(job, [job], {"k": job})
print(row, [row])
