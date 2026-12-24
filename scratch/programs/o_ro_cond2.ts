import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
function half(): Loose { return { column: 0.5 }; }
function f(l: Loose): number { return l.column / 2; }
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const w: Loose = cs.length > 1 ? c : half();
console.log(f(w), f(cs.length > 3 ? c : { column: 1.5 }), f(cs.length > 3 ? { column: 1.5 } : c), f(cs[7] ?? { column: 2.5 }));
