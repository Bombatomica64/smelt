class Bag<T> extends Set<T> { constructor(e?: Iterable<T> | null) { super(e); } }
class Reg<K, V> extends Map<K, V> { label = "r"; constructor(e?: Iterable<[K, V]> | null) { super(e ?? []); } }
console.log(new Bag().size, new Bag([1, 2, 2]).size, new Bag(new Set(["a"])).size);
console.log(new Reg().size, new Reg([["a", 1]]).size, new Reg(null).label);
const loose = new Reg(); loose.set("k", 1); loose.set(2, "v"); console.log(loose.size, loose.get("k"), [...loose.keys()].length);
for (const [k, v] of loose) console.log(k, v);
const b = new Bag(); b.add(1); b.add("x"); console.log(b.has("x"), [...b], b);
const any: unknown = loose; console.log(any instanceof Map, any instanceof Reg);
