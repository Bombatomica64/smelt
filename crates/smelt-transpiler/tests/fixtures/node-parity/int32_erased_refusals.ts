import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Maybe { column?: int32; }
interface Outer { inner: Cursor; }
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
const outer: any = { inner: { column: 3.5 } };
console.log(said(() => (outer as Outer).inner.column));
