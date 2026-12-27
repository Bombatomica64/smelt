// Container classes meeting generators, erased iteration and callbacks.
class Registry<K, V> extends Map<K, V> {
  label = "reg";
  constructor(entries?: Iterable<[K, V]> | null) {
    super(entries);
  }
  firstKey(): K | undefined {
    for (const key of this.keys()) return key;
    return undefined;
  }
  *upper(): Generator<string> {
    for (const [key, value] of this) yield `${String(key)}=${String(value)}`;
  }
}
class Tags extends Set<string> {
  joined(): string {
    return [...this].join("|");
  }
}
class Holder<T> {
  private listeners = new Set<(value: T) => void>();
  constructor(public value: T) {}
  on(listener: (value: T) => void): () => void {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  }
  set(value: T): void {
    this.value = value;
    this.listeners.forEach((listener) => listener(value));
  }
}
class Lists<T> {
  held = new Holder<T[]>([]);
  push(item: T): void {
    this.held.set([...this.held.value, item]);
  }
}
function asAny(value: any): string {
  const out: string[] = [];
  for (const item of value) out.push(JSON.stringify(item));
  return out.join(",");
}
const reg = new Registry<string, number>([["a", 1], ["b", 2]]);
reg.set("c", 3);
console.log(reg.firstKey(), reg.size, [...reg.upper()].join(" "), reg.label);
console.log(asAny(reg));
console.log(reg instanceof Map, reg instanceof Registry);
const tags = new Tags(["x", "y", "x"]);
console.log(tags.joined(), tags.size, asAny(tags));
const loose: any = tags;
loose.add("z");
console.log(tags.joined(), loose.size, loose.has("z"), loose instanceof Set);
const looseReg: any = reg;
console.log([...looseReg.upper()].length, looseReg.get("b"), looseReg.label);
looseReg.set("d", 4);
console.log(reg.get("d"), reg.size);
const lists = new Lists<number>();
const off = lists.held.on((value) => console.log("got", value.length));
lists.push(4);
lists.push(5);
off();
lists.push(6);
console.log(lists.held.value);
const [first = 7, second = 8] = [undefined, null] as [number | undefined, number | null | undefined];
console.log(first, second);
console.log(reg, tags);
const plain: Map<string, number> = reg;
plain.delete("a");
console.log(reg.has("a"), plain === reg);
