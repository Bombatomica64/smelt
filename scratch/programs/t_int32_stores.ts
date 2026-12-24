import type { int32 } from "bun";

interface Cursor { column: int32; line?: int32; }
type Count = int32;

// Both halves of `&&` bound the value, and so does the arm of a conditional.
function next(a: int32): number { if (a >= 0 && a < 100) { const b: int32 = a + 1; return b; } return 0; }
function outside(a: int32): number { if (a < -5 || a > 5) { return 0; } const b: int32 = a; return b; }
function clamped(a: int32): number { return a < 10 ? take(a + 1) : take(10); }
// A `const` has the range of the value it is bound to.
function square(n: number): number { const low = n & 1023; const b: int32 = low * low + 1; return b / 2; }
function take(n: int32): number { return n * 1.5; }

// A default is a store of its own.
function step(by: int32 = 1): number { return by / 2; }
function wide(by: int32 = -7, times: int32 = 3): number { return by * times; }

// A literal is followed into the record it becomes.
const k = [1, 2].length;
const chosen: Cursor = k > 1 ? { column: 1 } : { column: 2 };
const list: Cursor[] = [{ column: 3 }, { column: 4, line: 5 }];
list.push({ column: 6 });
list[0] = { column: 7 };
const byName = new Map<string, Cursor>();
byName.set("a", { column: 8 });
const copy: Cursor = { ...chosen, line: 10 };

// Assignments inside expressions.
function counted(text: string): string {
  let out = "";
  let i: int32 = 0;
  while (i < text.length) { out += text[i++] + "."; }
  const last = (i = 40);
  return out + i + "," + last;
}
let total: int32 = 0;
function add(n: int32): number { return (total = (total + n) | 0); }

// Inheritance with one signature.
class Shape { sides: int32; constructor(sides: int32) { this.sides = sides; } count(): int32 { return this.sides; } }
class Square extends Shape { constructor() { super(4); } count(): int32 { return 40; } }
class Plain extends Shape {}

// A setter's parameter is an int32 slot.
class Dial { private at: int32 = 0; set value(v: int32) { this.at = v; } get value(): int32 { return this.at; } }
const dial = new Dial();
dial.value = 12;

console.log(next(5), next(-1), next(2147483647), outside(3), outside(9), clamped(4), clamped(99));
console.log(step(), step(5), wide(), wide(2), wide(undefined, 4));
console.log(chosen.column, list.map((c) => c.column).join(), list[1].line, byName.get("a")!.column);
console.log(copy.column, copy.line);
console.log(counted("abc"), add(3), add(4) / 2, total);
console.log(new Square().count(), new Square().sides, new Plain(5).count() / 2, dial.value / 5);
console.log((7 as Count) + 0.5, square(1027), square(-1));
