"""The builtin exception beside the class of that name in `shop`."""

import shop


def builtin() -> None:
    raise TimeoutError("slow")


def tried(kind: int) -> str:
    try:
        if kind == 0:
            shop.wait(2)
        else:
            builtin()
    except TimeoutError as error:
        return f"builtin {error}"
    except shop.TimeoutError as error:
        return f"shop {error.seconds}"
    return "none"


print(shop.waited())
print(tried(0), tried(1))
try:
    shop.wait(5)
except Exception as error:
    print(
        isinstance(error, TimeoutError),
        isinstance(error, shop.TimeoutError),
        isinstance(error, OSError),
    )
    print(type(error).__name__, repr(error))
try:
    builtin()
except Exception as error:
    print(
        isinstance(error, TimeoutError),
        isinstance(error, shop.TimeoutError),
        isinstance(error, OSError),
    )
