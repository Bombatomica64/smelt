// An object literal with no declared type whose `[Symbol.iterator]` member
// returns a `Generator<number>` (whose lib-default channels the checker
// spells `any`) is its own record: `for...of`, spread, `Array.from` and a
// hand-stepped `[Symbol.iterator]()` call the member, and every call starts a
// fresh generator. A `Dict` would iterate the literal's entries instead.
let opened = 0;
function* nat(): Generator<number> {
  opened++;
  try { let i = 0; while (true) yield i++; } finally { console.log("closed", opened); }
}
function run(): void {
  const counted = { label: "c", [Symbol.iterator]: () => nat() };
  for (const x of counted) { if (x > 1) break; console.log(counted.label, x); }
  const letters = { [Symbol.iterator]: function* () { yield "p"; yield "q"; } };
  console.log([...letters].join("+"), Array.from(letters).length);
}
run();
const seq = { [Symbol.iterator]: () => nat() };
const it = seq[Symbol.iterator]();
console.log(it.next().value, it.next().value, opened);
for (const x of seq) { if (x > 2) break; console.log("top", x); }
console.log(opened);
