RATES: dict[str, float] = {"eur": 1.5, "usd": 2.5}
KNOWN: set[str] = {"eur", "usd"}
WALKED: dict[str, float] = {"b": 1.5, "a": 2.5}


def rate(name: str) -> float:
    return RATES.get(name, -1.5)


def walked(name: str) -> float:
    return WALKED.get(name, -1.5)
