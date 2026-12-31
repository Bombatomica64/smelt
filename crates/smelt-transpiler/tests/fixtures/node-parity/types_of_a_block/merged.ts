export {};
function mergedAbove(): string {
  interface M { a: number }
  interface M { b: number }
  const f = (h: M): string => `${h.a}${h.b}`;
  return f({ a: 1, b: 2 });
}
console.log(mergedAbove());
namespace N { export interface V { a: string } export interface V { b: string } export namespace D { export interface W { c: string } export interface W { d: string } } }
const nv: N.V = { a: "a", b: "b" }; const dw: N.D.W = { c: "c", d: "d" };
console.log(nv.a + nv.b + dw.c + dw.d);
function merged(): string {
  const f = (h: M): string => `${h.a}${h.b}`;
  interface M { a: number }
  interface M { b: number }
  return f({ a: 1, b: 2 });
}
console.log(merged());
