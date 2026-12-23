// A record with an `int32` property, only read under types that say `number`.
import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Maybe { column?: int32; }
interface Loose { column: number; }
interface Open { column?: number; }

const c: Cursor = { column: 5 };
const l: Loose = c;
console.log(l.column / 2);
const half = (p: Loose): number => p.column / 2;
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
console.log(half(c), cs.map(half).join());
function halves(ps: Loose[]): number[] { return ps.map((p) => p.column / 2); }
console.log(halves(cs).join());
class Holder { at: Loose; constructor(at: Loose) { this.at = at; } read(): number { return this.at.column / 2; } }
console.log(new Holder(c).read());
function pick(o: Open): number { return (o.column ?? 1) / 2; }
const m: Maybe = {};
console.log(pick(c), pick(m), JSON.stringify(l));
