from dataclasses import dataclass


@dataclass
class Order:
    ref: str
    parts: list[str]

    def name(self) -> str:
        return "order " + self.ref


class Refused(Exception):
    pass
