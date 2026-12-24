import type { int32 } from "bun";
interface Cursor { column: int32; }
class K { pick(c: Cursor): number { return c.column / 2; } }
function f(c: Cursor): number { return c.column / 2; }
const p = { column: 7, label: "a" }; console.log(new K().pick(p));
