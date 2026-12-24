import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }

function f(): number { let x = 1; const g = () => { x = 1.5; }; g(); const a: int32 = x; return a; }
console.log(f());
