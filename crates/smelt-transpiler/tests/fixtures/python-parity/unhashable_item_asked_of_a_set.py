from typing import Any

s: set[Any] = {1}
a: Any = s
k: Any = {4}
print(k in s, k in a)
s.discard(k)
