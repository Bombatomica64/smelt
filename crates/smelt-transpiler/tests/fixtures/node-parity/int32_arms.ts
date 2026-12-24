import type { int32 } from "bun";

// An int32 record as one arm of an expression whose context says `number`. The
// context names the result's type only where it can hold what the other arm
// gives, absences included.
interface Cursor { column: int32; }
interface Loose { column: number; }
interface Named { column: number; name: string; }
const cursor: Cursor = { column: 4 };
const wide: Loose = { column: 0.5 };
const named: Named = { column: 2.5, name: "n" };

function literal(w: Loose | undefined, up: boolean) { return w || (up ? cursor : { column: 1.5 }); }
function absent(w: Loose | undefined, up: boolean, d?: Cursor | null) { return w || (up ? cursor : d); }
function gone(w: Loose | undefined, up: boolean) { return w || (up ? undefined : cursor); }
function longer(w: Loose | undefined, up: boolean) { return w || (up ? cursor : named); }
function anything(w: Loose | undefined, up: boolean, o: any) { return w || (up ? cursor : o.n); }
function inPlace(w: { column: number } | undefined, up: boolean, o: any) { return w || (up ? cursor : o.n); }
function fallback(c: Cursor | undefined, o: any): Loose { return c ?? o.l; }

console.log(literal(undefined, true).column, literal(undefined, false).column, literal(wide, true).column);
console.log(absent(undefined, true)?.column, absent(undefined, false), absent(undefined, false, null), absent(undefined, false, cursor)?.column, absent(wide, false)?.column);
console.log(gone(undefined, true), gone(undefined, false)?.column, gone(wide, true)?.column);
console.log(longer(undefined, true).column, longer(undefined, false).column, longer(wide, false).column);
const o: any = { n: 3, l: { column: 6.5 } };
console.log(anything(undefined, false, o), anything(undefined, true, o).column, anything(wide, true, o).column);
console.log(inPlace(undefined, false, o), inPlace(undefined, true, o).column);
console.log(fallback(undefined, o).column, fallback(cursor, o).column);
