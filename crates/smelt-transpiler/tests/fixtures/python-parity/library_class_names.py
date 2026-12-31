import threading
from threading import Event as Flag


class Event:
    def __init__(self, value: str) -> None:
        self.value = value


item: Event = Event("local")
ready = threading.Event()
signal: Flag = Flag()
peer = ready
peer.set()
print(item.value, ready.is_set(), signal.is_set())
