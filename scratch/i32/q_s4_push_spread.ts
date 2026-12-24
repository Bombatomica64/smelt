import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

const ls: Loose[] = [{ column: 1.5 }];
const cs: Cursor[] = [];
cs.push(...ls);
console.log(cs[0].column);
