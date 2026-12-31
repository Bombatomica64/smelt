from choices import managed, normal, pick, recover

print(pick("a", False), pick(21, True))
print(recover("b", True), recover(42, False))
print(normal("c", False), normal(7, True))
print(managed(21, False), managed(7, True))
