from typing import Any


def width(value: int) -> int:
    return value.bit_length()


def dynamic_width(value: Any) -> Any:
    return value.bit_length()


print((255).bit_length(), width(0), width(-256), width(2**130))
print(dynamic_width(True), dynamic_width(False), dynamic_width(-(2**90)))
try:
    dynamic_width("12")
except AttributeError:
    print("no bit length")
