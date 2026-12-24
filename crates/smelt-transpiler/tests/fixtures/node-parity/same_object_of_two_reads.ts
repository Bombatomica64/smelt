// `===` and `==` between two reads that may find nothing compare the objects,
// never what is in them, and two absent values are the same.
interface Pt { x: number; label?: string }
class C { v = 1; }
const a: Pt = { x: 1 }, b: Pt = { x: 1 };
const ps: Pt[] = [a, b, a];
const cs: C[] = [new C(), new C()];
const m = new Map<string, Pt>([["a", a], ["b", b]]);
const cm = new Map<string, C>([["a", new C()], ["b", new C()]]);
const ls: number[][] = [[1], [1]];
const strs = ["s", "s"];
console.log(ps[0] === ps[1], ps[0] === ps[2], ps[0] !== ps[1], ps[5] === ps[6], ps[0] === ps[6]);
console.log(cs[0] === cs[1], cs[0] === cs[0], ls[0] === ls[1], ls[1] === ls[1], strs[0] === strs[1]);
console.log(m.get("a") === m.get("b"), m.get("a") === m.get("a"), cm.get("a") === cm.get("b"), cm.get("z") === cm.get("y"));
const p = ps[0], q = ps[1];
if (p && q) console.log(p === q, p == q);
console.log(ps[0] == ps[1], cs[0] == cs[1], ls[0] == ls[1]);
