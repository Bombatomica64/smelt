from tables import KNOWN, RATES, WALKED, rate, walked


def look(name: str) -> float:
    return RATES.get(name, -2.5)


for name in ["eur", "usd", "gbp", "constructor"]:
    print(name, look(name), rate(name), name in RATES, name in KNOWN)
for key in WALKED:
    print(key, WALKED[key], walked(key))
