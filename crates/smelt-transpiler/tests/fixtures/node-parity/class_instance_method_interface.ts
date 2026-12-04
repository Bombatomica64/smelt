// A class instance at a slot typed by a method-bearing interface is the same
// object there: the interface's methods run the instance's own methods on the
// instance's own state, a property the class answers with a getter is read
// live, a method returning a value at a `void` slot is called for its
// effect, and the interface value `===` the instance.

interface Store<K, V> {
  set(key: K, value: V): void;
  get(key: K): V | undefined;
  has(key: K): boolean;
  clear(): void;
  size: number;
}

class ListStore<K, V> {
  private entries = new Map<K, V>();
  reads = 0;
  // Returns the store (chainable), where the interface's `set` is `void`.
  set(key: K, value: V): ListStore<K, V> {
    this.entries.set(key, value);
    return this;
  }
  get(key: K): V | undefined {
    this.reads++;
    return this.entries.get(key);
  }
  has(key: K): boolean {
    return this.entries.has(key);
  }
  // Returns a fresh store, where the interface's `clear` is `void`.
  clear(): ListStore<K, V> {
    this.entries.clear();
    return new ListStore<K, V>();
  }
  get size(): number {
    return this.entries.size;
  }
}

// Directly as a parameter.
function fill(store: Store<string, number>): number {
  store.set("a", 1);
  store.set("b", 2);
  store.set("a", 3);
  return store.size;
}
const direct = new ListStore<string, number>();
console.log(fill(direct), direct.size, direct.get("a"), direct.reads);

// Inside an object literal, as an optional field with a default.
interface Options<V> {
  cache?: Store<string, V>;
  label: string;
}
function cached(options: Options<string>, key: string, make: () => string): string {
  const cache = options.cache ?? new ListStore<string, string>();
  if (cache.has(key)) {
    return `${options.label}:hit:${cache.get(key)}`;
  }
  const made = make();
  cache.set(key, made);
  return `${options.label}:miss:${made}:${cache.size}`;
}
const shared = new ListStore<string, string>();
console.log(cached({ cache: shared, label: "x" }, "k", () => "v1"));
console.log(cached({ cache: shared, label: "x" }, "k", () => "v2"));
console.log(cached({ label: "none" }, "k", () => "v3"));
console.log(shared.size, shared.has("k"), shared.get("k"));

// Kept in a variable: a write through the instance is read through the
// interface, and the other way round; identity holds.
const kept: Store<string, string> = shared;
shared.set("z", "zz");
console.log(kept.size, kept.get("z"));
kept.clear();
console.log(shared.size, kept.size, kept === shared, kept !== shared);
const again: Store<string, string> = shared;
console.log(again === kept);
const other: Store<string, string> = new ListStore<string, string>();
console.log(other === kept);

// Inside the options literal of a generic function whose option type
// depends on the function's own parameter (the literal is built as a map,
// then adapted to the options record field by field).
function memo<F extends (arg: string) => string>(
  fn: F,
  options: { cache?: Store<any, ReturnType<F>>; prefix?: string } = {},
): (arg: string) => ReturnType<F> {
  const cache = options.cache ?? new ListStore<string, ReturnType<F>>();
  return (arg: string) => {
    if (cache.has(arg)) {
      return cache.get(arg)!;
    }
    const made = fn(arg) as ReturnType<F>;
    cache.set(arg, made);
    return made;
  };
}
const userCache = new ListStore<string, string>();
const upper = memo((s: string) => s.toUpperCase(), { cache: userCache });
console.log(upper("a"), upper("b"), upper("a"), userCache.size, userCache.has("b"), userCache.reads);
