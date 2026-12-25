import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Maybe { column?: int32; }
interface Outer { inner: Cursor; }
function said(read: () => unknown): string {
  try { return `read ${read()}`; } catch (e) { return `${e instanceof TypeError} ${(e as Error).message}`; }
}
// Handed over as the record, which names the property.
function column(c: Cursor): unknown { return c.column; }
function property(o: any): string { return said(() => column(o as Cursor)); }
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
// One member read off the asserted value.
console.log(said(() => (optional as Maybe).column));
function end(m: Maybe): unknown { return m.column; }
console.log(said(() => end(optional as Maybe)));
const outer: any = { inner: { column: 3.5 } };
console.log(said(() => (outer as Outer).inner.column));
function inner(o: Outer): unknown { return o.inner.column; }
console.log(said(() => inner(outer as Outer)));
