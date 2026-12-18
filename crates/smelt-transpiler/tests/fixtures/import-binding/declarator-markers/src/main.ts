import { a2, b2 } from "./m.ts";

// Each binding is initialized where its own declarator ends, so a later
// declarator of the same statement reads an earlier one.
const fns: Array<() => number> = [];
function register(cb: () => number): void {
  fns.push(cb);
}
register(read);
register(readB);
register(sum);
const a = 1,
  b = read() + 1,
  c = readB() * 10;
function read(): number {
  return a;
}
function readB(): number {
  return b;
}
const { x, y } = { x: 2, y: 3 },
  total = sum();
function sum(): number {
  return x + y;
}
let l1 = 1,
  l2 = readL();
function readL(): number {
  return l1;
}
l1 = 5;
// The other way round, the later binding is not initialized yet.
const early = peek(),
  late = 4;
function peek(): string {
  try {
    return String(late);
  } catch (e) {
    return String(e);
  }
}
console.log(a, b, c, total, l2, l1, fns.map((f) => f()).join(","), a2, b2, early, late);
