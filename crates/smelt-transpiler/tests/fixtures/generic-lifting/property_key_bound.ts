// `K extends PropertyKey` keys a record: the key space bound lifts as the
// runtime's `SmeltToPropKey`, and each call binds K from the callback body.
function groupBy<T, K extends PropertyKey>(xs: readonly T[], key: (x: T) => K): Record<K, T[]> {
  const out = {} as Record<K, T[]>;
  for (const x of xs) {
    const k = key(x);
    if (!(k in out)) out[k] = [];
    out[k].push(x);
  }
  return out;
}

function keyBy<T, K extends PropertyKey>(xs: readonly T[], key: (x: T) => K): Record<K, T> {
  const out = {} as Record<K, T>;
  for (const x of xs) out[key(x)] = x;
  return out;
}

function countBy<T, K extends PropertyKey>(xs: readonly T[], key: (x: T) => K): Record<K, number> {
  const out = {} as Record<K, number>;
  for (const x of xs) {
    const k = key(x);
    out[k] = (out[k] ?? 0) + 1;
  }
  return out;
}

function zipObject<P extends PropertyKey, V>(keys: readonly P[], values: readonly V[]): Record<P, V> {
  const result = {} as Record<P, V>;
  for (let i = 0; i < keys.length; i++) {
    result[keys[i]] = values[i];
  }
  return result;
}

// A `K` value handed to a parameter typed by the bound itself.
function describeKey(key: PropertyKey): string {
  return typeof key === "symbol" ? "symbol" : typeof key + ":" + String(key);
}

function describeAll<K extends PropertyKey>(keys: readonly K[]): string[] {
  const out: string[] = [];
  for (let i = 0; i < keys.length; i++) {
    out.push(describeKey(keys[i]));
  }
  return out;
}

function firstKey<K extends PropertyKey>(ks: K[]): K | undefined {
  return ks[0];
}

const g = groupBy([1, 2, 3], (n) => (n % 2 ? "odd" : "even"));
console.log(g.odd.length, g.even.length, Object.keys(g).join(","));
// Numeric keys become string keys, enumerated in ascending integer order first.
const byLen = groupBy(["ccc", "a", "bb", "dd"], (s) => s.length);
console.log(Object.keys(byLen).join(","), byLen[2].join("|"));
const users = [{ id: 10, name: "x" }, { id: 2, name: "y" }];
const kb = keyBy(users, (u) => u.id);
console.log(Object.keys(kb).join(","), kb[2].name);
// A key callback returning `string | number`.
const mixed = keyBy([1, 2, 3, 30], (n) => (n > 2 ? "big" : n));
console.log(Object.keys(mixed).join(","), mixed[1], mixed.big);
const c = countBy(["b", "a", "b"], (s) => s);
console.log(JSON.stringify(c));
const z = zipObject(["b", "a", "10", "2"], [1, 2, 3, 4]);
console.log(JSON.stringify(z), Object.keys(z).join(","));
const zn = zipObject([3, 1, 2], ["x", "y", "z"]);
console.log(JSON.stringify(zn), zn[1]);
const sym = Symbol("s");
const zs = zipObject([sym, "a"], [1, 2]);
console.log(zs[sym], zs.a, Object.keys(zs).length);
console.log(firstKey(["z", "y"]), firstKey([7]));
console.log(describeAll(["q", "r"]).join(","), describeAll([5, 6]).join(","));
