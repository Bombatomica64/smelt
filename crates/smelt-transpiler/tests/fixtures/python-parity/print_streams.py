import sys

for i in range(300):
    print("out", i)
    if i % 50 == 49:
        print("err", i, file=sys.stderr)
print("no newline", end="")
raise ValueError("boom")
