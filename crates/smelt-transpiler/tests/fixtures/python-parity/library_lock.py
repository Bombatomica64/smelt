import threading
from threading import Lock

gate = threading.Lock()
alias = gate
print(gate.locked(), alias.acquire(False), gate.locked())
print(gate.acquire(blocking=False), alias.acquire(timeout=0.0))
alias.release()
print(gate.locked())
with gate as acquired:
    print(acquired, alias.locked())
print(alias.locked())

try:
    with alias:
        raise ValueError("leave")
except ValueError:
    print("released", gate.locked())

try:
    gate.release()
except RuntimeError:
    print("unlocked")

other = Lock()
print(other.acquire(), gate.locked())
other.release()
try:
    other.acquire(False, timeout=1.0)
except ValueError:
    print("invalid timeout")


def under_lock() -> bool:
    with gate:
        return alias.locked()


print(under_lock(), gate.locked())
