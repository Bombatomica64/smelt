from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from owner import Owner


class Report:
    def __init__(self, title: str, owner: Owner) -> None:
        self.title = title
        self.owner = owner


def attach(owner: Owner, title: str) -> Report:
    report = Report(title, owner)
    owner.report = report
    return report
