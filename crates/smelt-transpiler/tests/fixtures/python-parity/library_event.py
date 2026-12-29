from threading import Event

signal = Event()
peer = signal
print(signal.is_set(), signal.wait(0.0), peer.wait(timeout=-1.0))
peer.set()
print(signal.is_set(), signal.wait(), peer.wait(timeout=0.0))
signal.clear()
print(peer.is_set(), peer.wait(0.001))
signal.set()
peer.set()
print(signal.wait(None), Event().is_set())
