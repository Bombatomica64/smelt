import type { int32 } from "bun";
const counts = new Map<int32, int32>([[1, 2]]);
let total = 0;
for (const key of [1]) total += key * counts.get(key)!;
for (const key of [1]) { const got = counts.get(key); if (got !== undefined) total += got; }
for (const key of [1]) { const got = counts.get(key)!; total += got; }
console.log(total);
