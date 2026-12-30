"""Characters a pattern names by a name that is put in when the program runs."""

import re


def found(pattern: str, text: str) -> str:
    """What the pattern matches, or why Python refuses it."""
    try:
        return ascii(re.findall(pattern, text))
    except re.PatternError as error:
        return str(error)


TEXT = "5€ — ☃ ½"
CURRENCY = {"euro": "EURO SIGN", "pound": "POUND SIGN"}


def named(name: str) -> str:
    """The pattern of one character."""
    return rf"\N{{{name}}}"


print(found(r"\d\N{" + CURRENCY["euro"] + "}", TEXT), named("SNOWMAN"))
print(found(named("SNOWMAN"), TEXT), found(named("vulgar fraction one half"), TEXT))
print([found("[" + named(name) + "]", TEXT) for name in CURRENCY.values()])
print(found(r"\N{", TEXT), found(r"\N{" + "EM DASH", TEXT), sep=", ")
