import type { int32 } from "bun";
interface Cursor { column: int32; }
interface Loose { column: number; }
function g(n: number): void {}
function f(): void { let i: int32 = 0; g(i += 1); }
