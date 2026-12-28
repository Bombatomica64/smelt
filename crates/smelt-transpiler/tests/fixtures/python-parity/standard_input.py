import sys
from sys import argv as arguments


def inspect() -> None:
    print(len(arguments))
    arguments.append("one")
    print(sys.argv[1:])
    print(sys.stdin.read() == "")
    print(sys.stdin.read() == "")


inspect()
