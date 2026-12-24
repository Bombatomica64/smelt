import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
const c: Cursor = { column: 5 };
const cs: Cursor[] = [{ column: 1 }, { column: 2 }];
interface N { column: number; name: string; }
interface NC { column: int32; name: string; }
const n: NC = { column: 3, name: "a" };
function ren(p: N): void { p.name = "b"; }
ren(n);
console.log(n.name, n.column / 2);
