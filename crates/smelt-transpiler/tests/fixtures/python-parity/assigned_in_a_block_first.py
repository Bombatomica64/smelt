"""A module variable whose first assignment stands in a loop or a branch.

Such an assignment runs as often as its block does, so each run stores; it is
not the one value the variable starts with.
"""


class Counter:
    """Counts, and says when it is made."""

    def __init__(self, name: str) -> None:
        """Start at zero."""
        self.name = name
        self.count = 0
        print("made", name)


def report() -> str:
    """Read the module's variables from a function."""
    return f"{counter.name} {counter.count} {total}"


for step in range(3):
    counter = Counter(f"loop {step}")
    counter.count += 1
    total = step * 10
    print(report())

counter = Counter("last")
total = 7
print(report())

if len(counter.name) > 10:
    mode = "long"
else:
    mode = "short"
print(mode)
mode = "done"


def current() -> str:
    """Read the variable a branch assigned first."""
    return mode


print(current())
