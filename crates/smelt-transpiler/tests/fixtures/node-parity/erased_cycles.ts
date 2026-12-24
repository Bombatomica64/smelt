// An erased object that contains itself, read at a record type.
//
// Each erased object is one typed record while it is converted, whatever lies
// between it and itself.
interface Chain { id: number; next: Chain; }
interface Peers { id: number; kids: Peers[]; }
interface Maybe { id: number; next: Maybe | null; up?: Maybe; }
interface Keyed { id: number; by: Record<string, Keyed>; }
interface Held { id: number; map: Map<string, Held>; set: Set<Held>; }
interface Person { name: string; boss: Dog; }
interface Dog { tag: number; owner: Person; pals?: Dog[]; }
type Leaf = { kind: "leaf"; v: number };
type Tree = { kind: "tree"; kids: (Tree | Leaf)[]; up?: Tree };
interface Pair { id: number; pair: [number, Pair]; }
interface Link<T> { value: T; next: Link<T> | null; }
interface Loop { id: number; me: Loop; }
interface Part { id: number; whole: Whole; }
interface Whole { name: string; part: Part; }
interface Named { name: string; self?: Named; }
interface Fn { (): number; again?: Fn; tag: string; }
class Point { id = 1; next: Point | null = null; label() { return `p${this.id}`; } }

function chain(): string {
  const a = { id: 1 } as Chain;
  a.next = a;
  let at = a;
  let sum = 0;
  for (let i = 0; i < 4; i++) { sum += at.id; at = at.next; }
  return `${sum}`;
}
function list(): string {
  const a: any = { id: 1 };
  a.kids = [a, { id: 2, kids: [a] }];
  const n = a as Peers;
  return `${n.kids[0].kids[1].kids[0].id} ${n.kids[0] === n} ${n.kids[1].kids[0] === n}`;
}
function optional(): string {
  const a: any = { id: 1 };
  const b: any = { id: 2, next: a };
  a.next = b;
  b.up = b;
  const n = a as Maybe;
  return `${n.next!.next!.next!.id} ${n.next!.next === n} ${n.next!.up === n.next} ${n.up}`;
}
function record(): string {
  const a: any = { id: 3 };
  a.by = { x: a };
  const n = a as Keyed;
  return `${n.by["x"].by["x"].id} ${n.by["x"] === n}`;
}
function mapAndSet(): string {
  const a: any = { id: 4 };
  a.map = new Map([["x", a]]);
  a.set = new Set([a]);
  const n = a as Held;
  return `${n.map.get("x")!.map.get("x")!.id} ${n.map.get("x") === n} ${n.set.has(n)}`;
}
function twoRecords(): string {
  const m: any = { name: "ann" };
  const d: any = { tag: 7, owner: m };
  m.boss = d;
  d.pals = [d];
  const n = m as Person;
  return `${n.boss.owner.boss.tag} ${n.boss.owner === n} ${n.boss.pals![0] === n.boss}`;
}
function union(): string {
  const t: any = { kind: "tree", kids: [{ kind: "leaf", v: 5 }] };
  t.kids.push(t);
  t.up = t;
  const n = t as Tree;
  const k = n.kids[1];
  return k.kind === "tree" ? `${k.kids.length} ${k === n} ${n.up === n}` : "leaf";
}
function tuple(): string {
  const t: any = { id: 7 };
  t.pair = [1, t];
  const n = t as Pair;
  return `${n.pair[1].pair[1].id} ${n.pair[1] === n}`;
}
function cast<T>(value: unknown): T { return value as T; }
function generic(): string {
  const r: any = { value: 3 };
  r.next = { value: 4, next: r };
  const q = cast<Link<number>>(r);
  return `${q.next!.next!.value} ${q.next!.next === q}`;
}
function classRecord(): string {
  const a: any = { id: 5 };
  a.next = a;
  const p = a as Point;
  return `${p.next!.next!.id} ${p.next === p}`;
}
function getter(): string {
  const o: any = { id: 4, get me() { return this; } };
  const l = o as Loop;
  return `${l.me.me.id} ${l.me === l}`;
}
function parsed(): string {
  const root: any = JSON.parse('{"id":1,"next":{"id":2,"next":null}}');
  root.next.up = root;
  const n = root as Maybe;
  return `${n.next!.up!.id} ${n.next!.up === n} ${n.next!.next}`;
}
function functions(): string {
  const f: any = Object.assign(function hello() { return 1; }, { extra: 1 });
  f.self = f;
  const n = f as Named;
  const g: any = Object.assign(() => 3, { tag: "t" });
  g.again = g;
  const h = g as Fn;
  return `${n.name} ${n.self!.self!.name} ${h()} ${h.again!()} ${h.again!.again!.tag}`;
}
// Both sides are one object, before and after the conversion.
function writes(): string {
  const a: any = { id: 1, kids: [] };
  const b: any = { id: 2, kids: [a] };
  a.kids.push(b, a);
  const x = a as Peers;
  x.kids[0].id = 20;
  x.kids[0].kids[0].id = 10;
  const typed = `${a.id} ${b.id}`;
  a.id = 5;
  return `${typed} ${x.id} ${x.kids[1] === x} ${x.kids[0].kids[0].id}`;
}
// Converted twice, by way of a part first: still the same records.
function again(): string {
  const w: any = { name: "w" };
  w.part = { id: 1, whole: w };
  const p = w.part as Part;
  p.id = 8;
  const whole = w as Whole;
  w.name = "again";
  return `${w.part.id} ${whole.part === p} ${p.whole === whole} ${p.whole.name}`;
}

for (const run of [
  chain, list, optional, record, mapAndSet, twoRecords, union, tuple, generic,
  classRecord, getter, parsed, functions, writes, again,
]) console.log(run.name, run());
