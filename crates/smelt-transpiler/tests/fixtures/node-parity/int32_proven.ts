import type { int32 } from "bun";

// Values and records the compiler can prove.
interface Cursor { column: int32; }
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
interface Placed { column: int32; line: int32; }
function moreFields(): number { const p: Placed = { column: 7, line: 2 }; return new Sink().pick(p); }
class Tagged { column: int32 = 9; label = "a"; }
function tagged(): string { const t = new Tagged(); return new Sink().pick(t) + t.label; }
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

console.log(named(), guarded(4), guarded(12), subclass(), moreFields(), tagged(), either(true), either(false), fallback(), fallback({ column: 9 }));
console.log(counted());
console.log(extrema());
