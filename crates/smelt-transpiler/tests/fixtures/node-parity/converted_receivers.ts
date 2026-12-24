// A container read out of an erased object, or through a wider view of a class
// instance, is converted on the way: a change of it is stored back. A binding
// assigned as a whole through a pattern is replaced, whatever it holds.

// A property the record type does not declare, read back at its asserted type.
type HandlerSet<T> = { handler: T; keys: string[]; score: number };
type HandlerParams<T> = HandlerSet<T> & { params: Record<string, string>; seen: number[] };
class Router<T> {
  methods: Record<string, HandlerSet<T>>[] = [];
  add(method: string, handler: T, keys: string[]): void {
    this.methods.push({ [method]: { handler, keys, score: this.methods.length } });
  }
  match(method: string, given: Record<string, string>): HandlerParams<T>[] {
    const found: HandlerParams<T>[] = [];
    for (const m of this.methods) {
      const set = (m[method] || m["ALL"]) as HandlerParams<T>;
      if (set) {
        set.params = {};
        set.seen = [];
        found.push(set);
        for (const key of set.keys) {
          set.params[key] = given[key] ?? "none";
          set.seen.push(key.length);
        }
      }
    }
    return found;
  }
}
const router = new Router<string>();
router.add("GET", "first", ["id"]);
router.add("GET", "second", ["id", "name"]);
router.add("ALL", "third", ["id"]);
for (const set of router.match("GET", { id: "123" })) {
  console.log(set.handler, set.params["id"], set.params["name"], JSON.stringify(set.seen));
}

// A plain object held by an erased instance, two levels deep.
class Holder {
  static shared: { n: number } = { n: 1 };
  o: { n: number; deep: { m: number; list: number[] } } = { n: 1, deep: { m: 1, list: [1] } };
  counts: Record<string, number> = { a: 1 };
}
const holder = new Holder();
const loose: any = holder;
loose.o.n = 5;
loose.o.deep.m = 6;
loose.o.deep.list.push(7);
loose.counts["b"] = 8;
loose.counts.a += 1;
console.log(JSON.stringify(holder));
const looseClass: any = Holder;
looseClass.shared.n = 9;
console.log(Holder.shared.n);

// The fields of an instance seen at wider type arguments.
class Stack<V> {
  items: V[] = [];
  byName: Record<string, V> = {};
  names: string[] = [];
  top: { value: V | null } = { value: null };
  reset(): number {
    this.items = [];
    return 0;
  }
  refill(v: V): V {
    this.items = [v];
    return v;
  }
  put(v: V): void {
    this.items.push(v);
    this.items.push(this.refill(v));
  }
  *drain(v: V): Generator<number> {
    this.items.push(v);
    yield this.items.length;
  }
  async later(v: V): Promise<number> {
    this.items.push(v);
    return this.items.length;
  }
}
const numbers: Stack<number> = new Stack<number>();
const wide: Stack<unknown> = numbers;
const held = numbers.items;
wide.items.push(1);
wide.items[0] = 2;
wide.byName["k"] = 3;
wide.names.push("n");
wide.top.value = 4;
console.log(JSON.stringify(numbers), held === numbers.items, held.join());
function fill<T>(stack: Stack<T>, value: T): number {
  stack.items.push(value);
  stack.byName["f"] = value;
  stack.top.value = value;
  return stack.items.length;
}
function refilled<T>(stack: Stack<T>, value: T): number {
  return stack.items.push(stack.refill(value));
}
console.log(fill(numbers, 5), JSON.stringify(numbers));
console.log(fill(wide, 6), JSON.stringify(numbers));
console.log(fill(new Stack<string>(), "s"));
console.log(refilled(numbers, 1), numbers.items.join());
numbers.put(7);
console.log(numbers.items.join());
for (const size of wide.drain(8)) console.log(size, numbers.items.join());

// A module binding assigned through a pattern, from inside a function.
let list: number[] = [1];
let record: Record<string, number> = { a: 1 };
let names = new Map<string, number>([["a", 1]]);
let stack = new Stack<number>();
const firstList = list;
function replaceAll(): void {
  [list, record] = [[2, 3], { b: 2 }];
  [names, stack] = [new Map<string, number>([["b", 2]]), numbers];
}
replaceAll();
list.push(4);
console.log(firstList.join(), list.join(), JSON.stringify(record), [...names.keys()].join(), stack === numbers);

const later = async (): Promise<void> => {
  console.log(await wide.later(9), numbers.items.join());
};
void later();
