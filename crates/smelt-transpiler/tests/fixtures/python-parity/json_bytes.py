import base64
import json


def read(data: bytes) -> str:
    return json.loads(data)


# utf-8
print(read(b'"\xc3\xa9\xf0\x9f\xa6\x80"'))
# utf-8-sig
print(read(b'\xef\xbb\xbf"\xc3\xa9\xf0\x9f\xa6\x80"'))
# utf-16-le
print(read(b'"\x00\xe9\x00>\xd8\x80\xdd"\x00'))
# utf-16-be
print(read(b'\x00"\x00\xe9\xd8>\xdd\x80\x00"'))
# utf-32-le
print(read(b'"\x00\x00\x00\xe9\x00\x00\x00\x80\xf9\x01\x00"\x00\x00\x00'))
# utf-32-be
print(read(b'\x00\x00\x00"\x00\x00\x00\xe9\x00\x01\xf9\x80\x00\x00\x00"'))
# utf-16
print(read(b'\xff\xfe"\x00\xe9\x00>\xd8\x80\xdd"\x00'))
# utf-32
print(read(b'\xff\xfe\x00\x00"\x00\x00\x00\xe9\x00\x00\x00\x80\xf9\x01\x00"\x00\x00\x00'))

little: int = json.loads(b"1\0")
big: int = json.loads(b"\x002")
print(little, big)
document: dict[str, int] = json.loads(base64.urlsafe_b64decode("eyJrZXkiOjk5OTk5OTk5OTk5OTk5OTk5OTk5fQ=="))
print(document)
for invalid in [b"\x80", b"\xfe\xff\x00", b"\xff\xfe\0\0a", b"\0\0\xfe\xff\x01\0\0\0", b"\xef\xbb\xbf[1,]"]:
    try:
        print(read(invalid))
    except ValueError as error:
        print(str(error))
