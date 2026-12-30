// The property is a union of records, seen as a union of others and as a wider one.
type Circle = { kind: "circle"; r: number };
type Square = { kind: "square"; s: number };
type Round = { kind: "circle"; r: number };
type Tile = { kind: "square"; s: number };
type Text = { kind: "text"; t: string };
interface Own { shape: Circle | Square }
interface Seen { shape: Round | Tile }
interface More { shape: Round | Tile | Text }
function grow(o: Seen): void { if (o.shape.kind === "circle") o.shape.r *= 2; else o.shape.s *= 3; }
function swap(o: Seen): void { o.shape = o.shape.kind === "circle" ? { kind: "square", s: 1 } : { kind: "circle", r: 1 }; }
function label(o: More): void { o.shape = { kind: "text", t: "hi" }; }
const c: Circle = { kind: "circle", r: 2 };
const o: Own = { shape: c };
grow(o); console.log(c.r, o.shape === c);
swap(o); console.log(o.shape, JSON.stringify(o)); swap(o); grow(o); console.log(o.shape);
const m: More = o; grow(o); console.log(m.shape.kind === "circle" ? m.shape.r : 0);
label(o); console.log(m.shape, JSON.stringify(o));
let r = "none";
try { r = o.shape.kind === "circle" ? "c" : "s"; } catch (e) { r = String(e instanceof TypeError); }
console.log(r === "none" ? "none" : "read");
export {};
