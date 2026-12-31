import gzip


def read(data: bytes) -> None:
    try:
        print(gzip.decompress(data))
    except gzip.BadGzipFile:
        print("bad member")
    except EOFError:
        print("truncated")


first = bytes.fromhex("1f8b08000000000002ffcb48cdc9c9070086a6103605000000")
second = bytes.fromhex("1f8b08000000000002ff5328cf2fca490100cb423b4a06000000")
read(b"")
read(first)
read(first + second)
read(first + b"\x00\x00" + second + b"\x00")
read(b"plain")
read(b"\x1f\x8b")
read(bytes.fromhex("1f8b08000000000002ffcb48cdc9c9070086a61036050000"))
read(bytes.fromhex("1f8b08000000000002ffcb48cdc9c9070000a6103605000000"))
try:
    gzip.decompress(first + b"bad")
except OSError:
    print("bad trailing data")
