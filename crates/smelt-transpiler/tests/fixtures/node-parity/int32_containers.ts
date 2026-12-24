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

// A second name of a wider type: the same object, written or read.
function halve(p: Loose): void { p.column = 4; }
function through(cs: Cursor[]): string {
  halve(cs[0]);
  const l: Loose = cs[1];
  l.column = 1.5;
  const wide = l.column;
  cs[1].column = 8;
  return [cs[0].column / 8, wide, l.column].join();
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
// One arm is an int32 record, the other is written for the wider type.
function first(up: boolean, c: Cursor): Loose { return up ? c : { column: 1.5 }; }
function second(up: boolean, c: Cursor): Loose { return up ? { column: 1.5 } : c; }
function absent(c?: Cursor): Loose { return c ?? { column: 2.5 }; }
function arms(c: Cursor): string {
  const read = [first(true, c), first(false, c), second(true, c), second(false, c), absent(c), absent()].map((l) => l.column);
  first(true, c).column = 7;
  const whole = [c.column / 2];
  second(false, c).column = 9;
  whole.push(c.column / 2);
  absent(c).column = 11;
  whole.push(c.column / 2);
  return read.join() + " " + whole.join();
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
console.log(through(cursors()));
console.log(arms({ column: 5 }));
