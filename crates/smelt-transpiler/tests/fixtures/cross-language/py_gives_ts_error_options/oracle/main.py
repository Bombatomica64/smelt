from errors import NotFound, causeOf

gone = NotFound("no such page", {"cause": "disk"})
print(gone.message, causeOf(gone))
plain = NotFound("no such user")
print(plain.message, causeOf(plain))
