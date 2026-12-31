import builtins

payload = bytes.fromhex("00 01 02 03 04")
print(payload.hex(), payload.hex(":"), payload.hex("-", 2))
print(payload.hex(sep=" ", bytes_per_sep=-2), payload.hex(" ", 0))
print(builtins.bytes.fromhex("aaBB  \n\tCd\vEF").hex())
for text in ["", "  ", "F", "AB 0", "a b", "aG", "+1", "é0"]:
    try:
        print(bytes.fromhex(text).hex())
    except ValueError:
        print("invalid hex")
for separator in ["", "xx", "é"]:
    try:
        print(payload.hex(separator))
    except ValueError:
        print("invalid separator")
for malformed in ["ff z0", "ff 0z", "ff 0 ", "+a"]:
    try:
        print(bytes.fromhex(malformed).hex())
    except ValueError as error:
        print(str(error))
