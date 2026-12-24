import type { int32 } from "bun";

// Every program here is ordinary: nothing that is no int32 reaches a `column`
// of a `Cursor`. One function per operation, so that each is checked alone.
interface Cursor { column: int32; }
interface Loose { column: number; }
interface Doc { at: Cursor; }
interface LooseDoc { at: Loose; }

const cursors = (): Cursor[] => [{ column: 1 }, { column: 2 }, { column: 5 }];
const text = (ls: Loose[]): string => ls.map((l) => l.column).join();
const whole = (cs: Cursor[]): string => cs.map((c) => c.column).join();
const half = (c: Cursor): Loose => ({ column: c.column / 2 });

// The callback's result goes into the new list, not into the old one.
function map(cs: Cursor[]): string {
  const ls: Loose[] = cs.map((c) => ({ column: c.column / 2 }));
  const named = cs.map((c) => ({ column: c.column / 4, name: "a" }));
  return text(ls) + " " + text(cs.map(half)) + " " + named[0].column + named[0].name;
}
function flatMap(cs: Cursor[]): string {
  const ls: Loose[] = cs.flatMap((c) => [{ column: c.column / 2 }, { column: 0.5 }]);
  return text(ls);
}
function reduce(cs: Cursor[]): string {
  const sum = cs.reduce((acc, c) => ({ column: acc.column + c.column / 2 }), { column: 0.5 } as Loose);
  const last = cs.reduceRight((acc, c) => acc + c.column / 2, 0);
  const widest = cs.reduce((a, b) => (a.column > b.column ? a : b));
  return sum.column + " " + last + " " + widest.column / 2;
}
function from(cs: Cursor[]): string {
  const ls = Array.from(cs, (c) => ({ column: c.column / 2 }));
  return text(ls);
}
function search(cs: Cursor[]): string {
  const found = cs.find((c) => c.column > 1);
  const kept = cs.filter((c) => c.column > 1.5);
  return [found ? found.column / 4 : 0, kept.length, kept[0].column / 4, cs.findIndex((c) => c.column === 5),
    cs.some((c) => c.column > 4.5), cs.every((c) => c.column > 4.5), cs.includes(cs[1]), cs.indexOf(cs[2])].join();
}
function forEach(cs: Cursor[]): string {
  const out: Loose[] = [];
  cs.forEach((c, i) => { out.push({ column: c.column / 2 + i }); });
  return text(out);
}

// Elements move between lists of one type.
function change(cs: Cursor[]): string {
  cs.push({ column: 7 });
  cs.unshift({ column: 8 }, ...cs.slice(0, 1));
  const gone = cs.splice(1, 2, { column: 9 });
  const last = cs.pop();
  const first = cs.shift();
  return [whole(cs), whole(gone), last ? last.column / 2 : 0, first ? first.column / 4 : 0].join(" ");
}
function order(cs: Cursor[]): string {
  const sorted = [...cs].sort((a, b) => b.column - a.column);
  return whole(sorted) + " " + whole(cs.reverse());
}
function join(cs: Cursor[]): string {
  const both = cs.concat([{ column: 3 }]).concat(cs);
  const nested: Cursor[][] = [cs, [{ column: 4 }]];
  const filled: Cursor[] = new Array<Cursor>(2).fill({ column: 6 });
  return [whole(both), whole(nested.flat()), whole(filled), cs.at(-1)!.column / 2].join(" ");
}
function iterate(cs: Cursor[]): string {
  let out = "";
  for (const [i, c] of cs.entries()) { out += i + ":" + c.column / 2 + " "; }
  for (const c of cs) { out += c.column / 4 + " "; }
  return out;
}

// Maps, sets, records and tuples that hold both types.
function maps(cs: Cursor[]): string {
  const m = new Map<string, Cursor>();
  for (const c of cs) { m.set("k" + c.column, c); }
  const ls: Loose[] = [...m.values()].map((c) => ({ column: c.column / 2 }));
  let out = text(ls);
  m.forEach((c, k) => { out += " " + k + c.column / 4; });
  for (const [k, c] of m) { out += " " + k + c.column / 2; }
  m.delete("k1");
  return out + " " + m.size + " " + m.has("k2") + " " + (m.get("k5")?.column ?? 0.5) / 2;
}
function mixedMap(cs: Cursor[]): string {
  const m = new Map<Cursor, Loose>();
  m.set(cs[0], { column: 1.5 });
  let out = "" + m.get(cs[0])!.column;
  for (const [c, l] of m) { out += " " + (c.column + l.column); }
  return out + " " + [...m.values()][0].column + " " + [...m.keys()][0].column / 2;
}
function sets(cs: Cursor[]): string {
  const s = new Set<Cursor>(cs);
  s.add(cs[0]);
  s.delete(cs[1]);
  return [s.size, s.has(cs[0]), s.has(cs[1]), text([...s].map((c) => ({ column: c.column / 2 })))].join(" ");
}
function records(cs: Cursor[]): string {
  const r: Record<string, Cursor> = { a: cs[0] };
  r["b"] = { column: 2 };
  const ls = Object.values(r).map((c) => ({ column: c.column / 4 }));
  const ops: Record<string, (c: Cursor) => Loose> = { half };
  return [ops["half"](cs[2]).column, Object.keys(r).join(), text(ls), Object.entries(r)[1][1].column / 4].join(" ");
}
function tuples(cs: Cursor[]): string {
  const pair: [Cursor, Loose] = [cs[2], { column: 1.5 }];
  const pairs: [Cursor, Loose][] = [pair];
  return pair[0].column / 2 + " " + pair[1].column + " " + pairs[0][1].column + " " + pairs.slice()[0][0].column;
}

// A copy holds a number of its own.
function copies(c: Cursor): string {
  const l: Loose = { column: 0.5 };
  Object.assign(l, c);
  const spread: Loose = { ...c };
  spread.column = 1.5;
  l.column /= 2;
  return [l.column, spread.column, c.column].join();
}

// A method's own parameters, after its receiver.
class Ruler {
  at: int32 = 0;
  move(by: number, to: int32): number { this.at = to; return by; }
  gap(c: Cursor, l: Loose): number { return c.column - l.column; }
}
function methods(cs: Cursor[]): string {
  const r = new Ruler();
  return [r.move(1.5, 3), r.at / 2, r.gap(cs[2], { column: 0.5 })].join();
}

// How a method is reached does not change what its argument is stored into.
class Stepper extends Ruler {
  more = 0.5;
  move(by: number, to: int32): number { return super.move(by, to) * 2; }
}
interface Movable { move(by: number, to: int32): number; }
abstract class Shape {
  abstract grow(by: int32): number;
  twice(by: int32): number { return this.grow(by) + this.grow(by); }
}
class Square extends Shape {
  side: int32 = 0;
  grow(by: int32): number { this.side = (this.side + by) | 0; return this.side / 2; }
}
function reached(): string {
  const r: Ruler = new Stepper();
  const m: Movable = new Ruler();
  const o: Ruler | undefined = new Ruler();
  return [r.move(1.5, 3), r.at / 2, m.move(0.5, 4), o?.move(2.5, 5), new Square().twice(3)].join();
}

// Values and records the compiler can prove.
class Tab { column: int32 = 0; }
class Wide extends Tab { more = 0.5; }
class Sink {
  n: int32 = 0;
  put(n: int32): void { this.n = (this.n * 10 + n) | 0; }
  pick(c: Cursor): number { return c.column / 2; }
}
function named(): number { const s = new Sink(); const five = 5; s.put(five); return s.n / 2; }
function guarded(i: int32): number { const s = new Sink(); if (i < 10) { s.put(i + 1); } return s.n / 2; }
function subclass(): number { const w = new Wide(); w.column = 3; return new Sink().pick(w); }
interface Labelled { column: int32; label: string; }
function moreFields(): number { const p: Labelled = { column: 7, label: "a" }; return new Sink().pick(p); }
function either(up: boolean): number { return new Sink().pick(up ? { column: 1 } : { column: 2 }); }
function fallback(p?: Cursor): number { return new Sink().pick(p ?? { column: 2 }); }
function plain(n: int32): number { return n / 2; }
function counted(): string {
  const s = new Sink();
  let sum = 0;
  for (let i = 0; i < 3; i++) { s.put(i); sum += plain(i); }
  for (let i = 3; i > 0; i--) { s.put(i); sum += plain(i); }
  return s.n + " " + sum;
}
function extrema(): string {
  const s = new Sink();
  s.put(Math.max(1, 2));
  s.put(Math.min(7, "abc".length));
  s.put([1, 2, 3, 4].length);
  return s.n + " " + plain(Math.max(-3, -5)) + " " + plain(Math.min(3, 9));
}

// A second name of a wider type: the same object, written or read.
function halve(p: Loose): void { p.column = 4; }
function through(cs: Cursor[]): string {
  halve(cs[0]);
  const l: Loose = cs[1];
  l.column = 1.5;
  let own = "";
  try { own = String(cs[1].column); } catch (e) { own = String(e instanceof TypeError); }
  cs[1].column = 8;
  return [cs[0].column / 8, own, l.column].join();
}
function widest(up: boolean, c?: Cursor): string {
  const l: Loose = up ? cursors()[2] : { column: 1.5 };
  const m: Loose = c ?? { column: 2.5 };
  return l.column / 2 + " " + m.column / 2;
}
function show(p: Loose): number { return p.column / 2; }
function sum(ps: Loose[]): number {
  let s = ps.length;
  for (const p of ps) { s += p.column / 2; }
  for (let i = 0; i < ps.length; i++) { s += ps[i].column; }
  return s;
}
function nested(d: LooseDoc): number { const at = d.at; return at.column / 2; }
function maybe(p?: Loose): number { return p ? p.column / 2 : 0; }
function alias(c: Cursor): number { const l: Loose = c; const { column } = l; return l.column / 2 + column; }
function wider(cs: Cursor[]): string {
  const d: Doc = { at: { column: 3 } };
  return [show(cs[2]), sum(cs), nested(d), maybe(cs[0]), maybe(), alias(cs[2])].join();
}

console.log(map(cursors()));
console.log(flatMap(cursors()));
console.log(reduce(cursors()));
console.log(from(cursors()));
console.log(search(cursors()));
console.log(forEach(cursors()));
console.log(change(cursors()));
console.log(order(cursors()));
console.log(join(cursors()));
console.log(iterate(cursors()));
console.log(maps(cursors()));
console.log(mixedMap(cursors()));
console.log(sets(cursors()));
console.log(records(cursors()));
console.log(tuples(cursors()));
console.log(copies({ column: 5 }));
console.log(methods(cursors()));
console.log(wider(cursors()));
console.log(reached());
console.log(named(), guarded(4), guarded(12), subclass(), moreFields(), either(true), either(false), fallback(), fallback({ column: 9 }));
console.log(counted());
console.log(extrema());
console.log(through(cursors()));
console.log(widest(true), widest(false), widest(true, { column: 9 }));
