const log: string[] = [];
function e(n: string, v: number): number {
  log.push(n);
  return v;
}
function d(a: number, b: number = a * 2, c: number = e("c", a + b)): string {
  return `${a},${b},${c}`;
}
console.log(d(1), d(1, undefined), d(1, 5), d(1, undefined, 9), log.join());
function w(
  a: number = e("a", 1),
  b: number = e("b", a + 1),
  c: () => number = () => a + b,
): number {
  a = 100;
  return c();
}
log.length = 0;
console.log(w(e("x", 3)), w(), w(undefined, e("y", 4)), log.join());
function boom(): number {
  log.push("boom");
  throw new Error("no b");
}
function th(a: number, b: number = boom()): number {
  return a + b;
}
try {
  th(e("arg", 1));
} catch (x) {
  console.log((x as Error).message);
}
console.log(th(1, 2));
const fs = [th];
try {
  fs[0](1);
} catch (x) {
  console.log((x as Error).message);
}
try {
  (th as any)(1);
} catch (x) {
  console.log((x as Error).message);
}
console.log((th as any)(1, 2), log.join());
function nul(a: number | null = 4): string {
  return String(a);
}
console.log(nul(), nul(null), nul(undefined));
console.log(d.length, w.length, th.length, nul.length);
let count = 0;
function cnt(x: number = ++count): number {
  return x;
}
console.log(
  cnt(),
  cnt(5),
  cnt(),
  [1, 2].map(() => cnt()),
  count,
);
export {};
