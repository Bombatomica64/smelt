import type { int32 } from "bun";
function put<T>(o: { n: T }, v: T): void { o.n = v; } interface B { n: int32 } const b: B = { n: 1 }; put(b, 1.5); console.log(b.n);
