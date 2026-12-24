// Optional properties the object lacks, beside nested records, getters and statics.
interface Leaf { id: number; note?: string }
class Node_ { constructor(public id: number) {} }
class Tree { left?: Node_; constructor(public id: number) {} }
interface TreeView { id: number; left?: Leaf }
const t = new Tree(1); t.left = new Node_(2);
const v: TreeView = t;
v.left!.note = "n";
console.log(v.left === t.left, v.left!.note, JSON.stringify(t));
v.left!.id = 9;
console.log(t.left!.id, Object.keys(t.left!));

// The note is a number where the object was built.
interface Own { id: number; note: number }
interface Bare { id: number }
const own: Own = { id: 3, note: 4 };
const bare: Bare = own;
const leaf: Leaf = bare;
console.log(leaf.id, own.note);

// A getter beside an optional property nobody declares.
class Meter { #n = 0; get n(): number { return ++this.#n; } }
interface MeterView { n: number; unit?: string }
const m = new Meter();
const mv: MeterView = m;
console.log(mv.n, mv.n, m.n, mv.unit);
mv.unit = "kg";
console.log(mv.unit, Object.keys(m), JSON.stringify(m), "unit" in mv);

// A method under the name another view has optional.
class Tag { constructor(public id: number) {} note(): string { return "m" + this.id; } }
interface TagView { id: number; note?(): string }
const tag: Bare = new Tag(5);
const tv: TagView = new Tag(6);
console.log(tag.id, tv.note?.(), tv.note!());

// The static side.
class Config { static version = 1; }
interface Versioned { version: number }
interface Tagged { version: number; tag?: string }
const c: Versioned = Config;
const c2: Tagged = c;
c2.version = 2;
console.log(c.version, Config.version, c2.tag);
export {};
// again
