// Lists a loop fills, whose number of turns is known, wrong, odd or huge.

interface Wide {
  a: number; b: number; c: number; d: number; e: number; f: number; g: number; h: number;
  i: number; j: number; k: number; l: number; m: number; n: number; o: number; p: number;
  name: string;
}
function wide(at: number): Wide {
  return { a: at, b: 1, c: 2, d: 3, e: 4, f: 5, g: 6, h: 7, i: 8, j: 9, k: 10, l: 11, m: 12, n: 13, o: 14, p: 15, name: "w" + at };
}

function counted(n: number): number[] {
  const out: number[] = [];
  for (let i = 0; i < n; i++) out.push(i);
  return out;
}
function between(from: number, to: number): number[] {
  const out: number[] = [];
  for (let i = from; i < to; i += 2) out.push(i);
  return out;
}
function down(from: number): number[] {
  const out: number[] = [];
  for (let i = from; i > 0; i--) out.push(i);
  return out;
}
function labels(xs: number[]): string[] {
  const out: string[] = [];
  for (const x of xs) out.push("#" + x);
  return out;
}
function backwards(xs: number[]): number[] {
  const out: number[] = [];
  for (let i = xs.length - 1; i >= 0; i--) out.push(xs[i]);
  return out;
}
function row(first: number, text: string): number[] {
  const cur: number[] = [first];
  for (let j = 1; j <= text.length; j++) cur.push(cur[j - 1] + j);
  return cur;
}
function rows(height: number, text: string): number[][] {
  const out: number[][] = [];
  for (let i = 0; i < height; i++) {
    const cur: number[] = [i, i];
    for (let j = 0; j < text.length; j++) cur.push(j);
    out.push(cur);
  }
  return out;
}

console.log(counted(3), counted(0), counted(-3), counted(NaN), counted(-Infinity), counted(2.5), counted(-0.5));
console.log(between(1, 6), between(0.5, 4), between(5, 1), between(NaN, 4), between(-3, 0));
console.log(down(3), down(-1), down(NaN), down(2.5));
console.log(labels([4, 5]), labels([]), backwards([1, 2, 3]), backwards([]));
console.log(row(7, "abcd"), row(7, ""), rows(2, "xy"));

// Left early: a bound far above what the loop does.
function stops(limit: number): number[] {
  const out: number[] = [];
  for (let i = 0; i < limit; i++) {
    if (i === 3) break;
    out.push(i);
  }
  return out;
}
console.log(stops(1e12), stops(Infinity), stops(Number.MAX_VALUE));

function check(at: number): void {
  if (at === 3) throw new Error("turn " + at);
}
function numbersUntilThrow(limit: number): number[] {
  const out: number[] = [];
  for (let i = 0; i < limit; i++) {
    check(i);
    out.push(i);
  }
  return out;
}
function wideUntilThrow(limit: number): Wide[] {
  const out: Wide[] = [];
  for (let i = 0; i < limit; i++) {
    check(i);
    out.push(wide(i));
  }
  return out;
}
function longRow(): string[] {
  const out: string[] = ["head"];
  for (let i = 0; i <= 1000000000000; i++) {
    check(i);
    out.push("r" + i);
  }
  return out;
}
for (const limit of [1e12, Infinity, Number.MAX_VALUE, 2 ** 53, 1e9]) {
  try {
    console.log(numbersUntilThrow(limit).length);
  } catch (error) {
    console.log("numbers", (error as Error).message);
  }
  try {
    console.log(wideUntilThrow(limit).length);
  } catch (error) {
    console.log("wide", (error as Error).message);
  }
}
try {
  console.log(longRow().length);
} catch (error) {
  console.log("row", (error as Error).message);
}
console.log(wideUntilThrow(3).map((each) => each.name + each.p));

// The count computed before the loop is wrong.
function boundMoves(): number[] {
  let n = 2;
  const out: number[] = [];
  for (let i = 0; i < n; i++) {
    out.push(i);
    if (n < 6) n++;
  }
  return out;
}
function sourceGrows(xs: number[]): number[] {
  const out: number[] = [];
  for (const x of xs) {
    out.push(x);
    if (xs.length < 5) xs.push(x * 10);
  }
  return out;
}
function counterSkips(n: number): number[] {
  const out: number[] = [];
  let i = 0;
  while (i < n) {
    out.push(i);
    i += 1;
    out.push(-i);
  }
  return out;
}
console.log(boundMoves(), sourceGrows([1, 2]), counterSkips(3));

// The bound is read once more before the loop, unseen.
let calls = 0;
function bound(): number {
  calls++;
  return 3;
}
function calledBound(): number[] {
  const out: number[] = [];
  for (let i = 0; i < bound(); i++) out.push(i);
  return out;
}
class Counted {
  reads = 0;
  get size(): number {
    this.reads++;
    return 2;
  }
}
function getterBound(counted: Counted): number[] {
  const out: number[] = [];
  for (let i = 0; i < counted.size; i++) out.push(i);
  return out;
}
const counted2 = new Counted();
console.log(calledBound(), calls, getterBound(counted2), counted2.reads);

// Many lists kept, each with far fewer elements than turns.
function sparse(size: number): number {
  const kept: number[][] = [];
  for (let i = 0; i < size; i++) {
    const near: number[] = [];
    for (let j = 0; j < size; j++) if (j === i + 1) near.push(j);
    kept.push(near);
  }
  return kept.reduce((sum, near) => sum + near.length, 0);
}
console.log(sparse(300));

// Past the limit of what is reserved, the list grows as before.
const long = counted(20000);
console.log(long.length, long[8191], long[8192], long[19999]);
