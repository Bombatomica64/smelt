// Members whose names are numbers or texts, declared and read by them.
class A { 7 = 3; "x y" = "s"; 0x10 = "hex"; 1.5 = "half"; 1e21 = "big"; name = "n"; }
const a = new A();
console.log(a[7], a["7"], a["x y"], a[0x10], a["16"], a[1.5], a[1e21], a["name"]);
a[7] = 4; a["name"] = "m"; a[16] = "ten";
console.log(a[7] + 1, a.name, a[0x10]);
a[7] += 2; a[7]++; console.log(a[7]);
console.log(Object.keys(a).join());
interface Row { 0: string; 1: number }
const row: Row = { 0: "zero", 1: 1 };
console.log(row[0], row[1], row["0"]); row[1] = 5; console.log(row[1]);
const o = { 0x10: "a", 3: "b" }; console.log(o[16], o[3], Object.keys(o).join());
class B extends A { read(): number { return this[7]; } static 3 = "st"; }
console.log(new B().read(), new B()[7], B[3]);
const k = 7; console.log(a[k]);
function pick(of: A): number { return of[7]; } console.log(pick(a));
class M { 1(): string { return "one"; } get 2(): string { return "two"; } }
const m = new M(); console.log(m[1](), m[2]);
// A local named as a constant of the module is the key it holds itself.
const key: string = "size";
class Sizes { size = 1; [name: string]: number; constructor() { this.width = 2; this.depth = 3; } }
function total(of: Sizes): number { let sum = 0; for (const key of ["size", "width", "depth"]) sum += of[key]; return sum; }
function sizeAt(of: Sizes, key: string): number { return of[key]; }
const sizes = new Sizes(); console.log(total(sizes), sizeAt(sizes, "depth"), sizes[key]);
const label = "kept"; class Keyed { [label] = "module"; }
function labelled(label: "own"): number { return { own: 1, kept: 2 }[label]; }
const held = new Keyed(); for (const label of ["kept", "none"] as const) console.log(label, (held as any)[label]);
const step = "go"; class Walker { go(by: number) { return by + 1; } } const walker = new Walker(); console.log(walker[step](2), held[label]);
console.log(new Keyed()[label], new Keyed().kept, labelled("own"), { [label]: 5 }.kept);
// The text "#hidden" names no private field.
class Secret { #hidden = 42; open(): number { return this.#hidden; } }
const secret = new Secret(); console.log(secret.open(), (secret as any)["#hidden"]);
export {};
