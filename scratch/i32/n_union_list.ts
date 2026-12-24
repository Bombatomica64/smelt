import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
const ls: Loose[] = [{ column: 1.5 }, { column: 2.5 }];
const xs: (Cursor | string)[] = [c, "a"];
console.log(xs.map((x) => (typeof x === "string" ? x : String(x.column / 2))).join());
