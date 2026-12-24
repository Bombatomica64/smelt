import type { int32 } from "bun";
interface P { x?: int32; }
const p: P = { x: 1 };
const y: int32 = p.x !== undefined && p.x < 5 ? p.x + 1 : 0;
console.log(y);
