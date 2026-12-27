function f1(a: number, b?: number): void {}
function f2(a: number, b = 1, c: number): void {}
function f3(...r: number[]): void {}
function f4(a: number, b: number, ...r: number[]): void {}
function f5({ a }: { a: number }, [b]: number[]): void {}
console.log(f1.length, f2.length, f3.length, f4.length, f5.length);
const list: Function[] = [f1, f2, f3, f4, f5];
console.log(list.map((f) => f.length).join());
const anys: any[] = [f1, f2, f3, f4, f5];
console.log(anys.map((f) => f.length).join());
const al: (a: number, b: number, c: number) => void = f1;
console.log(al.length);
const unk: unknown = f2;
if (typeof unk === "function") console.log(unk.length);
console.log(
  f4.bind(null, 1).length,
  f4.bind(null, 1, 2, 3).length,
  f2.bind(null).length,
  (f1 as any).bind(null, 1).length,
);
const reg = new Map<string, (...a: any[]) => unknown>([
  ["a", f1],
  ["b", f3],
  ["c", (x: number, y: number) => x],
]);
for (const [k, v] of reg) console.log(k, v.length);
const o: Record<string, Function> = {
  f1,
  g: (a: number, b = 2) => a,
  async h(a: number, b: number) {},
  *i(a: number) {},
};
for (const k in o) console.log(k, o[k].length);
class C {
  m(a: number, b?: string) {}
  static s(a = 1, b: number) {}
  constructor(a: number, b: number) {}
}
class D extends C {}
class E {}
console.log(C.length, C.prototype.m.length, C.s.length, D.length, E.length);
const h = (fn: (...a: any[]) => unknown) => fn.length;
console.log(
  h((a: number, b: number) => a),
  h((a: number) => a),
  h(() => 1),
  h((...a: number[]) => 1),
);
export {};
