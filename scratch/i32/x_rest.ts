import type { int32 } from "bun";
interface B { n: int32 } const src = { n: 1.5 }; const b: B = { ...src }; console.log(b.n);
