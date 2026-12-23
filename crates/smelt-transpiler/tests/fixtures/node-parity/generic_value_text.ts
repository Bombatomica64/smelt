// The text of a value of a type parameter: `String(value)`, a template and
// `"" + value` ask one question of the value, and the function stays generic.
class Box<T> { value: T; constructor(value: T) { this.value = value; } }
class Named { label = "n"; toString(): string { return "named " + this.label; } }
class Plain { a = 1; }

function text<T>(value: T): string { return String(value); }
function template<T>(value: T): string { return `<${value}>`; }
function added<T>(value: T): string { return "" + value + "|"; }
function given<T>(value?: T): string { return String(value); }
function noted<T>(value: T): Box<T> { console.log(String(value)); return new Box(value); }
function passed<T>(value: T): Box<T> { return noted(value); }
function keyed<T>(values: T[]): T[] {
  const seen = new Set<string>();
  return values.filter((value) => { const key = `${value}`; if (seen.has(key)) return false; seen.add(key); return true; });
}
function all<T>(value: T): void { console.log(text(value), template(value), added(value)); }

all(3); all(-0); all(1e21); all(1e-7); all(NaN); all(true); all(false);
all(null); all(undefined); all(10n); all("s"); all("");
all([1, 2]); all([[1], [2, 3]]); all({ a: 1 }); all(new Named()); all(new Plain());
all(/a/g); all(new Error("boom"));
const either: (number | string | null)[] = [1, "two", null];
for (const one of either) all(one);
all<number | null>(null); all<number | undefined>(undefined); all<number | null>(4);
console.log(given(), given(1), given<number | null>(null));

const sym = Symbol("s");
console.log(text(sym));

function wide(): Box<number | string> { return noted(3); }
const box = wide(); box.value = "s"; console.log(box.value);
const own = passed(3); own.value += 1; console.log(own.value);
const xs = [1];
const held = passed(xs); xs.push(2); console.log(held.value, held.value === xs);
const named = new Named();
const kept = passed(named); named.label = "m"; console.log(String(kept.value), kept.value === named);
console.log(keyed([1, 2, 1]), keyed(["a", "a"]));

// Read off a record, where a missing property is not a `null` one.
interface Two<T> { v: T; w?: T }
class Pair<A, B> { left: A; right: B; constructor(left: A, right: B) { this.left = left; this.right = right; } }
function opt<T>(o: Two<T>): string { return String(o.v) + String(o.w); }
function inPlace<T>(o: { v: T; w?: T }): string { return String(o.v) + String(o.w); }
function sides<T>(pair: Pair<string, T>): string { return `${pair.left}=${pair.right}`; }
const none: number | null = null;
console.log(opt<number>({ v: 1 }), opt<number>({ v: 1, w: 2 }));
console.log(opt<number | null>({ v: none }), opt<number | null>({ v: 1, w: none }));
console.log(inPlace<number>({ v: 1 }), inPlace<number>({ v: 1, w: 2 }));
console.log(inPlace<number | null>({ v: none }), inPlace<number | null>({ v: 1, w: none }));
console.log(sides(new Pair("a", 1)), sides(new Pair<string, number | null>("b", none)));

// Both absent values are members of a `Set`, in a generic function and out of one.
type Either = number | null | undefined;
function distinct<T>(items: T[]): string { return [...new Set<T>(items)].map((item) => String(item)).join(); }
function holds<T>(items: T[], item: T): boolean { return new Set<T>(items).has(item); }
const eithers: Either[] = [null, undefined, 1, null, undefined];
console.log(distinct<Either>(eithers), distinct<number | null>([null, 1, null]), new Set<Either>(eithers).size);
console.log(holds<Either>([null], undefined), holds<Either>([undefined], null), holds<Either>([null], null));

// An element past the end is `undefined`; one a loop reads is there.
function head<T>(items: T[]): string { return String(items[0]); }
function last<T>(items: T[]): string { const item = items[items.length - 1]; return `${item}`; }
function later<T>(items: T[]): () => string { const item = items[1]; return () => "" + item; }
function each<T>(items: T[]): string { let out = ""; for (const item of items) out += String(item); return out; }
function counted<T>(items: T[]): string { let out = ""; for (let at = 0; at < items.length; at++) { const item = items[at]; out += `${item};`; } return out; }
console.log(head(["a"]), head<string>([]), last([1, 2]), last<string>([]), later(["a", "b"])(), later(["a"])());
console.log(each<number | null>([1, null, 2]), counted(["a", "b"]), each<string>([]), counted<string>([]));

// `x?.toString()` asks for the same text, and a chosen value may be such a text.
function described<T>(key?: T): string { return "got " + key?.toString(); }
function received<K extends object>(...args: [key?: K]): string { return "got " + args[0]?.toString(); }
function chosen(value: any, other: string): string { return value.length === 0 ? other : value + other; }
console.log(described(5), described("s"), described(), described(new Named()), described([1, 2]));
console.log(described(null), described<number | null>(null), described<number | undefined>(undefined));
console.log(received([1, 2]), received(undefined), received({ a: 1 }), received(new Named()));
function stored<T>(key: string, value: T): string { const map = new Map<string, T>(); map.set(key, value); return String(map.get("k")); }
console.log(stored<number | null>("k", null), stored<number | null>("j", null), stored("k", 1));
console.log(chosen(3, "x"), chosen("", "y"), chosen("a", "b"));
