"""An `IntEnum` with methods, `auto()` and a constructor of its own."""

from enum import IntEnum, auto


class codes(IntEnum):
    def __new__(cls, value: int, phrase: str = "") -> "codes":
        obj = int.__new__(cls, value)
        obj._value_ = value
        obj.phrase = phrase
        return obj

    phrase: str

    CONTINUE = 100, "Continue"
    OK = 200, "OK"
    NOT_FOUND = 404, "Not Found"
    TEAPOT = 418

    @classmethod
    def get_reason_phrase(cls, value: int) -> str:
        try:
            return codes(value).phrase
        except ValueError:
            return ""

    @classmethod
    def is_error(cls, value: int) -> bool:
        return 400 <= value <= 599

    @property
    def family(self) -> int:
        return self // 100


print(codes.OK, repr(codes.OK), codes.OK.phrase, codes.OK == 200, codes.NOT_FOUND.family, repr(codes.TEAPOT.phrase))
print(
    codes.get_reason_phrase(404),
    repr(codes.get_reason_phrase(999)),
    codes.is_error(codes.NOT_FOUND),
    [c.name for c in codes],
)


class Step(IntEnum):
    ONE = auto()
    TWO = auto()
    TEN = 10
    NEXT = auto()

    def doubled(self) -> int:
        return self * 2

    def after(self) -> "Step":
        return Step(self + 1)

    def __str__(self) -> str:
        return f"step {self.value}"


print([s.doubled() for s in Step], Step.ONE.after(), repr(Step.TEN.after()), f"{Step.TWO}", Step.NEXT)
total = 0
total += Step.TEN
total -= Step.ONE
print(
    total,
    -Step.ONE,
    ~Step.ONE,
    +Step.TWO,
    Step.TEN / 4,
    Step.TEN // 4,
    Step.TEN % 4,
    2**Step.TWO,
    1 << Step.TWO,
    Step.TEN & 2,
    Step.ONE | Step.TWO,
)
