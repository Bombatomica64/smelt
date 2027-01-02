"""`split` and `rsplit` without a separator: 3,000 texts, every kind of whitespace, every limit."""


def main() -> None:
    spaces = [" ", "\t", "\n", "\x1c", "\x1f", "\u00a0", "\u3000", "\u2028", "\x85", "  "]
    words = ["a", "né", "日本", "🦀x", "-", "\u200b"]
    seed = 7
    total = 0
    for turn in range(3000):
        text = ""
        seed = (seed * 1103515245 + 12345) % 2147483648
        draw = seed // 7
        for _ in range(turn % 9):
            text += spaces[draw % 10] if draw % 3 else words[draw // 3 % 6]
            draw = draw // 5
        for most in range(-2, 4):
            left = text.split(None, most)
            right = text.rsplit(None, most)
            total = (total * 31 + sum(len(part) for part in left) * 7 + len(left) + len("|".join(right)) * 3) % 1000003
            if turn % 250 == 8:
                print(repr(text), most, left, right)
    print(total)


main()
