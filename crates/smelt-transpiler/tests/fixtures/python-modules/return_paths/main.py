from choices import normal, pick, recover

print(pick("a", False), pick(21, True))
print(recover("b", True), recover(42, False))
print(normal("c", False), normal(7, True))
