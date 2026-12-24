import type { int32 } from "bun";

// An int32 read out of a value whose type says less: a literal beside a string,
// `any`, `unknown`, a parsed text, an element of an erased list, a union.
interface Cursor { column: int32; }
interface Labelled { column: int32; label: string; }
interface Loose { column: number; }
interface Maybe { column?: int32; other: int32 | null; }
interface Outer { inner: Cursor; all: int32[]; }
class Sink { pick(c: Cursor): number { return c.column / 2; } }

function moreFields(): number { const p: Labelled = { column: 7, label: "a" }; return new Sink().pick(p); }
function label(p: Labelled): string { return p.label + p.column / 2; }
function fromAny(o: any): number { return (o as Cursor).column / 2; }
function fromUnknown(o: unknown): number { return (o as Cursor).column / 2; }
function bare(o: unknown): number { const n = o as int32; return n / 2; }
function maybe(o: any): string { const m = o as Maybe; return `${m.column} ${m.other}`; }
function outer(o: any): number { const v = o as Outer; return v.inner.column / 2 + v.all.length + v.all[1] / 2; }
function wordy(w: Loose | undefined, up: boolean, c: Cursor) { return w || (up ? c : "text"); }
function wordyLeft(w: Loose | undefined, up: boolean, c: Cursor) { return w || (up ? "text" : c); }
function counted(w: Loose | undefined, up: boolean, c: Cursor) { return w ?? (up ? c : 7); }
function column(v: Loose | string | number): string { return typeof v === "object" ? `column ${v.column}` : `${v}`; }

console.log(moreFields(), label({ column: 3, label: "b" }));
console.log(fromAny({ column: 5 }), fromUnknown({ column: -5, more: true }), fromAny(JSON.parse('{"column":2147483647}')));
console.log(bare(9), bare(0), bare(-2147483648));
console.log(maybe({ column: 1, other: null }), maybe({ other: 2 }));
console.log(outer({ inner: { column: 3 }, all: [1, 2, 3] }));
const cursor: Cursor = { column: 4 };
const wide: Loose = { column: 0.5 };
console.log(column(wordy(undefined, true, cursor)), column(wordy(undefined, false, cursor)), column(wordy(wide, true, cursor)));
console.log(column(wordyLeft(undefined, true, cursor)), column(wordyLeft(undefined, false, cursor)), column(wordyLeft(wide, true, cursor)));
console.log(column(counted(undefined, true, cursor)), column(counted(undefined, false, cursor)), column(counted(wide, true, cursor)));
const up = cursor.column > 3;
const r = up ? cursor : { column: 1.5 };
const s = up ? { column: 1.5 } : cursor;
console.log(r.column, s.column);
