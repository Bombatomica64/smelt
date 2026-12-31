// A function writes through a record it sees at `unknown`: a list, one list in two members,
// and `undefined` where the record holds a record, a union or a list.
interface Shelf<V> { items: V[]; more?: V[] }
function replace(shelf: Shelf<unknown>): void { const own: unknown[] = ["n"]; shelf.items = own; own.push("later"); shelf.more = shelf.items; }
const shelf: Shelf<string> = { items: ["a"] };
const before = shelf.items;
replace(shelf); console.log(shelf.items, shelf.more, shelf.items === shelf.more, before, before === shelf.items);
shelf.items.push("mine"); console.log(shelf.more!.length);
function read(shelf: Shelf<unknown>, list: unknown[]): boolean { return shelf.items === list; }
console.log(read(shelf, shelf.items), read(shelf, before));
function put(shelf: Shelf<unknown>): void { shelf.items = []; }
function add(shelf: Shelf<unknown>): void { shelf.items.push("z"); }
const plain: Shelf<string> = { items: ["a"] };
add(plain); console.log(plain.items.length, plain.items);
put(plain); console.log(plain.items.length);
interface Box<V> { value: V }
interface In { value: string }
function clear(box: Box<unknown>): string { box.value = undefined; return box.value === undefined ? "absent" : "there"; }
const nested: Box<In> = { value: { value: "in" } };
console.log(clear(nested), nested.value === undefined);
type Arm = In | number;
const union: Box<Arm> = { value: { value: "in" } };
console.log(clear(union), union.value === undefined);
const lists: Box<In[]> = { value: [{ value: "in" }] };
console.log(clear(lists), lists.value === undefined);
interface Out { name: string }
const records: Box<In | Out> = { value: { name: "out" } };
console.log(clear(records), records.value === undefined);
