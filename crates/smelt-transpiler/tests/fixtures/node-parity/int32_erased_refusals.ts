import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Maybe { column?: int32; }
interface Listed { all: int32[]; }
interface Either { held: int32 | string; }
function said(read: () => unknown): string {
  try { return `read ${read()}`; } catch (e) { return `${e instanceof TypeError} ${(e as Error).message}`; }
}
function property(o: any): string { return said(() => (o as Cursor).column); }
console.log(property({ column: 2 }));
console.log(property({ column: 1.5 }));
console.log(property({ column: -0 }));
console.log(property({ column: NaN }));
console.log(property({ column: 2147483648 }));
console.log(property({ column: "3" }));
console.log(property({ column: null }));
console.log(property({}));
console.log(property(JSON.parse('{"column":0.25}')));
const optional: any = { column: 2.5 };
console.log(said(() => (optional as Maybe).column));
const list: any = { all: [1, 2.5] };
console.log(said(() => (list as Listed).all.length));
const text: any = { held: "t" };
const half: any = { held: 0.5 };
console.log(said(() => (text as Either).held), said(() => (half as Either).held));
const alone: unknown = 1.5;
console.log(said(() => alone as int32));
