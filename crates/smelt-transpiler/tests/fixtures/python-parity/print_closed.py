import sys


def report(count: int) -> None:
    for i in range(count):
        print("line", i)


print("first")
print("the first print did not fail", file=sys.stderr)
try:
    report(100000)
except OSError as error:
    print("caught", error, file=sys.stderr)
print("after", file=sys.stderr)
