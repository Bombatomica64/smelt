import sys


def stop(code: int) -> None:
    try:
        sys.exit(code)
    finally:
        print("cleanup")


try:
    stop(7)
except SystemExit as exc:
    print("caught", str(exc))

stop(0)
