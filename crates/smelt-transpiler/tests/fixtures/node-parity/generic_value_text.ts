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

// A missing element stays missing wherever it goes: out of a call, into a new
// or an existing record, a list, an instance, a closure's variable or result.
interface Slot<T> { v: T }
function first<T>(items: T[]): T { return items[0]; }
function chain<T>(items: T[]): T { return first(items); }
function fill<T>(slot: Slot<T>, items: T[]): void { slot.v = items[0]; }
function viaCall<T>(items: T[]): string { return String(first(items)); }
function viaChain<T>(items: T[]): string { return `${chain(items)}`; }
function viaRecord<T>(items: T[]): string { const slot: Slot<T> = { v: items[0] }; return String(slot.v); }
function viaWrite<T>(items: T[], one: T): string { const slot: Slot<T> = { v: one }; slot.v = items[0]; return String(slot.v); }
function viaFill<T>(items: T[], one: T): string { const slot: Slot<T> = { v: one }; fill(slot, items); return String(slot.v); }
function viaClass<T>(items: T[]): string { return String(new Box(items[0]).value); }
function viaCallback<T>(items: T[]): string { const read = () => items[0]; return String(read()); }
function viaGiven<T>(items: T[], pick: (items: T[]) => T): string { return String(pick(items)); }
function viaMapped<T>(items: T[]): string { return [0].map((at) => items[at]).map((item) => String(item)).join("+"); }
function viaPush<T>(items: T[]): string { const out: T[] = []; out.push(items[0]); let all = ""; for (const item of out) all += String(item); return all; }
function viaCapture<T>(items: T[], one: T): string { let held = one; const put = () => { held = items[0]; }; put(); return String(held); }
function viaKey<T>(items: Record<string, T>, one: T): string { let item = one; item = items["k"]; return String(item); }
function viaKeyPush<T>(items: Record<string, T>): string { const out: T[] = []; out.push(items["k"]); let all = ""; for (const item of out) all += String(item); return all; }
function honest<T>(items: Record<string, T>): string { const item = items["k"]; return String(item) + text(items["j"]); }
function beside<T>(items: T[], one: T): string { const item = first(items); console.log(item); return String(one); }
function called<T>(items: T[]): string { const read = (item: T) => String(item); let all = ""; for (const item of items) all += read(item); return all; }
console.log(viaCall(["a"]), viaCall<string>([]), viaCall<number>([]), viaChain(["a"]), viaChain<string>([]));
console.log(viaRecord(["a"]), viaRecord<string>([]), viaRecord<number>([]));
console.log(viaWrite(["a"], "z"), viaWrite<string>([], "z"), viaFill(["a"], "z"), viaFill<string>([], "z"));
console.log(viaClass(["a"]), viaClass<string>([]), viaCallback(["a"]), viaCallback<string>([]));
console.log(viaGiven(["a"], first), viaGiven<string>([], first), viaMapped(["a"]), viaMapped<string>([]));
console.log(viaPush(["a"]), viaPush<string>([]), viaCapture(["a"], "z"), viaCapture<string>([], "z"));
console.log(beside(["a"], "z"), beside<string>([], "z"), called(["a", "b"]), called<string>([]));
console.log(viaKey({ k: "a" }, "z"), viaKey<string>({}, "z"), viaKeyPush({ k: "a" }), viaKeyPush<string>({}));
console.log(honest({ k: "a", j: "b" }), honest<string>({}));
