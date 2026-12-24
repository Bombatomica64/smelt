import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cursor: Cursor = { column: 4 };
const wide: { column: number } = { column: 0.5 };
function pick(up: boolean, c: Cursor | undefined, o: any): any { const l: Loose | undefined = up ? c ?? undefined : undefined; return l ?? o.n; }
function hint(c: Cursor | undefined, o: any): Loose { return c ?? o.l; }
console.log(pick(true, cursor, {}).column, pick(false, cursor, { n: 3 }), hint(undefined, { l: { column: 2.5 } }).column, hint(cursor, {}).column);
