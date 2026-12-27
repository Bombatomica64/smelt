from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from report import Report


class Owner:
    def __init__(self, name: str) -> None:
        self.name = name
        self.report: Report | None = None


def title(owner: Owner) -> str:
    report = owner.report
    return report.title if report is not None else "none"
