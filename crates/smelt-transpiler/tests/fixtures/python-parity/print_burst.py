def work(rounds: int) -> int:
    total = 0
    for i in range(rounds):
        total = (total * 31 + i) % 1000003
    return total


for part in range(2):
    for i in range(200):
        print("part", part, "line", i)
    print("computed", work(2000000))
for i in range(200):
    print(i, end="," if i % 10 != 9 else "\n")
