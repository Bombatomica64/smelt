// Writes through a union whose value is a record or a dictionary: the arm held
// is the caller's object, whichever it is.
interface Box<T> { v: T }
interface Opt { a?: number; v?: number; z?: number }
type Item = Box<number> | Record<string, number>;
type Entry = Opt | Record<string, number>;

function setProperty(o: Item, next: number): void { o.v = next; }
function setKey(o: Entry, key: "a" | "v" | "z", next: number): void { o[key] = next; }
function addOne(o: Item): void { o.v += 1; }
function drop(o: Entry): boolean { return delete o.v; }
function keyNamed(text: string): "a" | "v" | "z" { return text === "first" ? "a" : text === "last" ? "z" : "v"; }

const box: Box<number> = { v: 1 };
const dict: Record<string, number> = { a: 1, v: 2, z: 3 };
const opt: Opt = { a: 1, v: 2, z: 3 };

setProperty(box, 3);
setProperty(dict, 4);
console.log(box.v, dict.v);
addOne(box);
addOne(dict);
console.log(box.v, dict.v);

for (const text of ["first", "middle", "last"]) {
  setKey(opt, keyNamed(text), text.length);
  setKey(dict, keyNamed(text), text.length);
}
console.log(JSON.stringify(opt), JSON.stringify(dict));

// A dictionary's property deleted and written again comes last.
console.log(drop(opt), drop(dict), "v" in opt, "v" in dict, opt.v, dict.v);
console.log(Object.keys(opt).join(), Object.keys(dict).join());
setKey(opt, "v", 9);
setKey(dict, "v", 9);
console.log("v" in opt, opt.v, Object.keys(dict).join(), JSON.stringify(dict));

// A dictionary that is itself a view of a record.
function asDictionary(o: Record<string, number>): Item { return o; }
const held = { v: 1, w: 2 };
const seen = asDictionary(held);
setProperty(seen, 5);
addOne(seen);
console.log(held.v, held.w);
const outside: Record<string, number> = held;
setProperty(outside, 7);
setKey(outside, "z", 8);
console.log(held.v, outside.v, JSON.stringify(held), drop(outside), JSON.stringify(held));
