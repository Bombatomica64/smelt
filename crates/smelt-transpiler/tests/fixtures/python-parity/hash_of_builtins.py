print(hash(5), hash(True), hash(-1), hash(2**61 - 1), hash(2**61), hash(-(2**70)), hash(1.0), hash(0.5), hash(None) == hash(None))
print(hash("a") == hash("a"), hash((1, 2)) == hash((1, 2)), hash((1, 2)), hash(()), hash((1, (2, True))))
print(hash(1.5), hash(float("inf")), hash(-0.25), hash(1e300))
