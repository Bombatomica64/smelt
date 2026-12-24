import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const cursor: Cursor = { column: 4 };
const wide: { column: number } = { column: 0.5 };
interface Named { column: number; name: string; }
const named: Named = { column: 2.5, name: "n" };
function pick(w: Loose | undefined, up: boolean) { return w || (up ? cursor : named); }
function opt(w: { column: number; name?: string } | undefined, up: boolean) { return w || (up ? cursor : named); }
console.log(pick(undefined, true).column, pick(undefined, false).column, opt(undefined, true).column, opt(undefined, false).column);
