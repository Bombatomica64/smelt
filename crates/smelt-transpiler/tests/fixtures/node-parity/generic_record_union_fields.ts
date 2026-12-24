// A field `T | string` of a generic record: what is read from it is the object the
// record holds, so a write through it is a write to the record. The records are built
// by functions, whose own variables are gone when the field is read.
interface Slot<T> { held: T | string; rows?: T[] | string; run?: [(v: T | string) => T | string, number] }
interface Age { age: number }
class Dog { constructor(public age: number, public name: string) {} }
function older(a: Age): void { a.age += 1; }
function push<U>(o: U[] | string, next: U): void { if (typeof o !== "string") o.push(next); }
function dogs(): Slot<Dog> { return { held: new Dog(1, "d") }; }
function ages(): Slot<Age> { return { held: { age: 1 } }; }
function lists(): Slot<number[]> { return { held: [1] }; }
function numbers(): Slot<number> { return { held: 1, rows: [1], run: [(v) => v, 1] }; }
const kennel = dogs();
if (typeof kennel.held !== "string") { kennel.held.age = 5; older(kennel.held); }
const first = kennel.held;
if (typeof first !== "string") { first.age *= 2; console.log(first === kennel.held); }
console.log(JSON.stringify(kennel));
const ageSlot = ages();
if (typeof ageSlot.held !== "string") { ageSlot.held.age = 7; older(ageSlot.held); }
console.log(JSON.stringify(ageSlot));
const listSlot = lists();
if (typeof listSlot.held !== "string") listSlot.held.push(2);
push(listSlot.held, 3);
const list = listSlot.held;
if (typeof list !== "string") { list[0] = 9; list.push(4); }
console.log(JSON.stringify(listSlot), list === listSlot.held);
const slot = numbers();
if (slot.rows !== undefined) { if (typeof slot.rows !== "string") slot.rows.push(2); push(slot.rows, 3); }
console.log(JSON.stringify(slot.rows));
slot.held = "s"; console.log(slot.held);
if (slot.run) { console.log(slot.run[0]("r"), slot.run[0](2)); slot.run[0] = (v) => "p" + v; console.log(slot.run[0](3)); }
function later(): void { slot.held = 4; if (typeof slot.rows === "object") slot.rows.push(5); }
function heldNow(): number | string { return slot.held; }
later(); console.log(heldNow(), JSON.stringify(slot.rows));
// Lists and tuples of `T | string`: the field, an alias and a tuple item are one list.
interface Opts<T> { many: (T | string)[]; pair: [(T | string)[], number]; maybe?: (T | string)[]; run: [(v: T | string) => T | string, number] }
const o: Opts<number> = { many: [1], pair: [[1], 2], run: [(v) => v, 1] };
o.many.push("s"); o.pair[0].push("t"); o.many[0] = 5;
o.maybe = [3]; o.maybe.push("q"); const m = o.maybe; if (m) m[0] = "z";
const held = o.many; held.push(8);
console.log(JSON.stringify(o.many), JSON.stringify(o.pair), JSON.stringify(o.maybe), held === o.many, o.run[0]("r"), o.run[0](2));
o.pair[1] = 9; o.pair[0] = ["n"]; o.run[0] = (v) => "p" + v;
console.log(JSON.stringify(o.pair), o.run[0](3));
// A list of `T | string` whose first owner is gone: built in a function, kept by a
// constant of the module and read in a function, or never named at all.
interface Rows<T> { many: (T | string)[]; pair: [(T | string)[], T | string] }
function rowsOf(first: number): Rows<number> { return { many: [first, "a"], pair: [[first], first] }; }
function record<T>(first: T): Rows<T> { return { many: [first], pair: [[first, "g"], "h"] }; }
const shared: Rows<number> = { many: [1], pair: [[2], 3] };
function grow(): void { shared.many.push("w"); shared.many[0] = 8; shared.pair[0].push(6); }
function firstOf(): number | string | undefined { return shared.many[0]; }
grow(); grow(); console.log(firstOf(), JSON.stringify(shared));
const mine = rowsOf(4), kept = mine.many;
kept.push(5); mine.many[0] = "b"; mine.pair[0].push("c"); mine.pair[0][0] = 7;
console.log(JSON.stringify(mine), kept === mine.many);
const made = record(1); made.many.push("m"); made.pair[0][0] = 2;
const madeDogs = record(new Dog(3, "e")); const inside = madeDogs.many[0];
if (typeof inside !== "string" && inside !== undefined) inside.age = 9;
console.log(JSON.stringify(made), JSON.stringify(madeDogs));
export {};
