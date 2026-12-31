import base64
from base64 import urlsafe_b64decode as decode


def unpad(text: str) -> bytes:
    return decode(text + "=" * (-len(text) % 4))


raw = b"\xfb\xff"
print(base64.b64encode(raw), base64.urlsafe_b64encode(raw))
print(decode("-_8="), decode(b"+/8="), unpad("-_8"))
print(base64.b64decode("Z m!9v\n"), base64.b64decode(b"\xffYWJj"))
print(decode(base64.urlsafe_b64encode(b"hello")), decode("Zh==="))
print(base64.b64decode(base64.b64encode(b"")), decode("===="))
for invalid in ["A", "Zg", "Zg=", "☃"]:
    try:
        print(decode(invalid))
    except ValueError as error:
        print(str(error))

print(int.from_bytes(decode("-_8="), "big"))
print(int.from_bytes(b"\xff\x00", signed=True))
print(int.from_bytes(b"\x00\xff", "little", signed=True))
print(int.from_bytes(bytes=b"\x00\xff", byteorder="little"))
print(int.from_bytes(b"\x01\x00\x00\x00\x00\x00\x00\x00\x00"))
print(int.from_bytes(b"", signed=True))
