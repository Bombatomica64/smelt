"""Characters a pattern names, by the names Unicode gives them."""

import re


def found(pattern: str, text: str) -> str:
    """What the pattern matches, or why Python refuses it."""
    try:
        return ascii(re.findall(pattern, text))
    except re.PatternError as error:
        return str(error)


TEXT = "a—b\u2013c\n\x07 5€ é 가一"
DASH = re.compile(r"\w\N{EM DASH}\w")

print(ascii(DASH.search(TEXT)), DASH.pattern, DASH)
print(ascii(re.sub(r"\s*[\N{EN DASH}\N{EM DASH}]\s*", " - ", "a — b\u2013c")))
print(found(r"\N{em dash}|\N{Euro Sign}", TEXT))
print(found(r"[\N{EN DASH}-\N{EM DASH}]", TEXT))
print(found(r"(?i)\N{LATIN CAPITAL LETTER E WITH ACUTE}", TEXT))
print(
    found(r"\N{LF}\N{ALERT}|\N{HANGUL SYLLABLE GA}\N{CJK UNIFIED IDEOGRAPH-4E00}", TEXT)
)
# A name a pattern gets when it runs, from a text of the program.
for name in ["EURO SIGN", "NO SUCH SIGN"]:
    print(found(r"5" + r"\N{EURO SIGN}".replace("EURO SIGN", name), TEXT))
print(found(r"a|\N{NO SUCH SIGN}", TEXT), found(r"[\N{EM_DASH}]", TEXT))
print(found(r"\N", TEXT), found(r"\N{}", TEXT), sep=", ")
# A text that is a name, and no pattern names it.
print("SNOWMAN")
# A backslash before it makes it plain text.
print(re.findall(r"\\N\{EM DASH\}", r"x\N{EM DASH}"))
