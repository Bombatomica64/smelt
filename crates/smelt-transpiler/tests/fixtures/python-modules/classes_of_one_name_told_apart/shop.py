class Order:
    def __init__(self, ref: str) -> None:
        self.ref = ref


class RefusedError(Exception):
    pass


def refuse(why: str) -> None:
    raise RefusedError(why)
