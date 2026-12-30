export {};
function at<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
const counts: Record<string, number> = { a: 1 };
console.log(at(counts, "a") + 1, at(counts, "b"), at(counts, "b") ?? 0);
const missing = at(counts, "zz");
if (missing) console.log("bad"); else console.log("nothing");
let total = 0;
for (const k of ["a", "c"]) total += at(counts, k) ?? 10;
console.log(total);
