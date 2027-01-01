from errors import NotFound, causeOf

options = {"cause": "disk"}
gone = NotFound("no such page", options)
print(gone.message, causeOf(gone))
plain = NotFound("no such user")
print(plain.message, causeOf(plain))
