lines: list[str] = []


def note(line: str) -> None:
    lines.append(line)


note("log " + __name__)
