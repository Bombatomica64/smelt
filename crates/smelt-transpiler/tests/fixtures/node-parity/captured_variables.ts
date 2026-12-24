type Read = () => number;
const show = (reads: Read[]): string => reads.map((f) => f()).join();

function outer(): string {
  let v = 0;
  const reads: Read[] = [];
  for (const n of [1, 2, 3]) {
    v = n * 10;
    reads.push(() => v);
  }
  return show(reads);
}
function whileLoop(): string {
  let i = 0;
  const reads: Read[] = [];
  while (i < 3) {
    i += 1;
    reads.push(() => i);
  }
  return show(reads);
}
function item(): string {
  const reads: Read[] = [];
  for (const n of [1, 2, 3]) reads.push(() => n);
  for (let n of [1, 2, 3]) {
    n += 100;
    reads.push(() => n);
    n += 1;
  }
  return show(reads);
}
function counter(): string {
  const reads: Read[] = [];
  for (let i = 0; i < 3; i++) reads.push(() => i);
  for (let i = 0; i < 6; i++) {
    i += 1;
    reads.push(() => i);
  }
  return show(reads);
}
function pairs(): string {
  const reads: Read[] = [];
  for (const [k, n] of new Map([["a", 1], ["bb", 2]])) reads.push(() => k.length * 10 + n);
  for (const [i, n] of [7, 8].entries()) reads.push(() => i + n);
  for (const { x, y = 5 } of [{ x: 1 }, { x: 2, y: 3 }] as { x: number; y?: number }[]) reads.push(() => x + y);
  for (const k in { one: 1, three: 3 }) reads.push(() => k.length);
  return show(reads);
}
function mixed(): string {
  let last = -1;
  const reads: Read[] = [];
  for (const n of [1, 2]) {
    const own = n;
    let sum = 0;
    for (const m of [1, 2]) {
      sum += m * n;
      last = sum;
      reads.push(() => own * 1000 + sum * 100 + last);
    }
  }
  return show(reads);
}
function writes(): string {
  const bumps: Read[] = [];
  for (let n of [1, 2]) bumps.push(() => (n += 1));
  return `${bumps[0]!()} ${bumps[0]!()} ${bumps[1]!()}`;
}
function param(n: number): string {
  const reads: Read[] = [];
  while (n > 0) {
    n -= 1;
    reads.push(() => n);
  }
  return show(reads);
}
function late(): string {
  const reads: Read[] = [];
  let found: number;
  do {
    found = reads.length;
    reads.push(() => found);
  } while (reads.length < 3);
  return show(reads);
}
function objects(): string {
  let current: { id: number } = { id: 0 };
  const reads: Read[] = [];
  for (const id of [4, 5]) {
    current = { id };
    reads.push(() => current.id);
  }
  return show(reads);
}
function called(): number {
  let v = 0;
  let total = 0;
  for (const n of [1, 2, 3]) {
    v = n;
    total += [10, 20].map((m) => m * v).reduce((a, b) => a + b, 0);
  }
  return total;
}
let top = 0;
const topReads: Read[] = [];
for (const n of [1, 2]) {
  top = n;
  topReads.push(() => top);
}
console.log(outer(), whileLoop(), item(), counter());
console.log(pairs(), mixed(), writes(), param(3), late(), objects(), called(), show(topReads));
function own(start: number): string {
  let v = start;
  const bump = (): number => (v += 1);
  const first = bump();
  return `${start} ${v} ${first} ${bump()} ${start}`;
}
function perTurn(limit: number): string {
  const out: (() => number)[] = [];
  for (let i = 0; i < 2; i++) {
    const base = limit;
    let left = limit;
    out.push(() => (left -= 1) * 100 + base);
  }
  return out.map((f) => f()).join() + "|" + out.map((f) => f()).join() + "|" + limit;
}
function text(word: string): string {
  let kept = word;
  const add = (more: string): void => { kept += more; };
  add("!"); add("?");
  return word + kept;
}
console.log(own(3), perTurn(9), text("hi"));
