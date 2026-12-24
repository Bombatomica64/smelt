import type { int32 } from "bun";

// An int32 read out of a value whose type says less: a literal beside a string,
// `any`, `unknown`, a parsed text, a union.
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
function maybe(o: any): string { const m = o as Maybe; return `${m.column} ${m.other}`; }
function outer(o: any): number { const v = o as Outer; return v.inner.column / 2 + v.all.length + v.all[1] / 2; }
function wordy(w: Loose | undefined, up: boolean, c: Cursor) { return w || (up ? c : "text"); }
function wordyLeft(w: Loose | undefined, up: boolean, c: Cursor) { return w || (up ? "text" : c); }
function column(v: Loose | string | number): string { return typeof v === "object" ? `column ${v.column}` : `${v}`; }

console.log(moreFields(), label({ column: 3, label: "b" }));
console.log(fromAny({ column: 5 }), fromUnknown({ column: -5, more: true }), fromAny(JSON.parse('{"column":2147483647}')));
console.log(fromAny({ column: 0 }), fromAny({ column: -2147483648 }));
console.log(maybe({ column: 1, other: null }), maybe({ other: 2 }));
console.log(outer({ inner: { column: 3 }, all: [1, 2, 3] }));
const cursor: Cursor = { column: 4 };
const wide: Loose = { column: 0.5 };
console.log(column(wordy(undefined, true, cursor)), column(wordy(undefined, false, cursor)), column(wordy(wide, true, cursor)));
console.log(column(wordyLeft(undefined, true, cursor)), column(wordyLeft(undefined, false, cursor)), column(wordyLeft(wide, true, cursor)));
const up = cursor.column > 3;
const r = up ? cursor : { column: 1.5 };
const s = up ? { column: 1.5 } : cursor;
console.log(r.column, s.column);

// A literal is built as its record: a generic one, one that extends another,
// one seen under a wider name, and those inside a list or another literal.
interface Named extends Cursor { name: string; }
interface Wide { column: number; name: string; }
interface Tag<T> { v: T; n: int32; }
function half(t: Tag<string>): string { return t.v + t.n / 2; }
function rename(w: Wide): void { w.name = "renamed"; }
const named: Named = { column: 3, name: "a" };
console.log(new Sink().pick(named));
rename(named);
console.log(named.name, named.column / 2);
const tag: Tag<string> = { v: "a", n: 3 };
console.log(half(tag), half({ v: "b", n: 5 }));
const mixed: (Cursor | string)[] = [cursor, "text"];
console.log(mixed.map((x) => (typeof x === "string" ? x : String(x.column / 8))).join());
const cursors: Cursor[] = [{ column: 1 }, { column: 2 }];
const wides: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const zipped = cursors.map((x, i) => ({ a: x, b: wides[i] }));
console.log(zipped[0].a.column / 2, zipped[1].b.column);
for (const [a, b] of cursors.map((x, i): [Cursor, Loose] => [x, wides[i]])) { console.log(a.column + b.column); }

// The record a condition lets through, or another.
function either(b: boolean, w: Loose) { return (b && cursor) || w; }
function seen(b: boolean, w: Loose): Loose { return (b && cursor) || w; }
function given(b: boolean, c: Cursor | undefined, w: Loose) { return (b && c) || w; }
function absent(b: boolean, w?: Loose) { return (b && cursor) || w; }
function words(b: boolean) { return (b && cursor) || "text"; }
console.log(either(true, wide).column, either(false, wide).column);
console.log(seen(true, wide).column, seen(false, wide).column);
console.log(given(true, cursor, wide).column, given(true, undefined, wide).column, given(false, cursor, wide).column);
console.log(absent(true)?.column, absent(false), absent(false, wide)?.column);
console.log(column(words(true)), column(words(false)));
