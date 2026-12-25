import sys

try:
    for i in range(100000):
        print("line", i, sep=": ", end=";\n")
    print("not reached", file=sys.stderr)
except ValueError:
    print("wrong clause", file=sys.stderr)
except OSError as error:
    print("end:", type(error).__name__, error, file=sys.stderr)
try:
    print("now", flush=True)
    print("not reached", file=sys.stderr)
except ConnectionError as error:
    print("flush:", type(error).__name__, error, file=sys.stderr)
