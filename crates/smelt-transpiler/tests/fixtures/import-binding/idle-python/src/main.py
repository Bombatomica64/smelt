from quiet import quiet
from log import lines

import first


def main() -> None:
    print(__name__, lines, quiet([1, 2, 3]), first.WIDTH)


if __name__ == "__main__":
    main()
