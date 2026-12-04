// A generic function whose callback returns Generator<T>, Iterable<T> or
// Iterator<T> keeps T, and its call sites bind T from the argument.
function headOf<T>(mk: () => T[]): T { return mk()[0]; }
function firstK<T>(mk: () => Generator<T>, k: number): T[] {
  const out: T[] = [];
  for (const x of mk()) { if (out.length >= k) break; out.push(x); }
  return out;
}
function drainIt<T>(mk: () => Iterable<T>): T[] {
  const out: T[] = [];
  for (const x of mk()) { out.push(x); }
  return out;
}
function stepIt<T>(mk: () => Iterator<T>, n: number): T[] {
  const it = mk();
  const out: T[] = [];
  for (let i = 0; i < n; i++) { const r = it.next(); if (r.done) break; out.push(r.value); }
  return out;
}
// A callback returning a callable keeps T when T reaches only that callable's
// result (`() => Iterable<T>` hands back a thunk the same way).
function callTwice<T>(mk: () => () => T[]): T[] { return mk()(); }
function* nat(): Generator<number> { let i = 0; while (true) { yield i++; } }
let log: string[] = [];
function* guarded(): Generator<string> {
  try { yield "x"; yield "y"; yield "z"; } finally { log.push("closed"); }
}
console.log(headOf(() => [3, 4]));
console.log(firstK(nat, 3).join(","));
console.log(firstK(function* () { yield "a"; yield "b"; }, 5).join(","));
console.log(firstK(guarded, 1).join(","), log.join(","));
console.log(drainIt(() => [true, false]).join(","));
console.log(stepIt(() => nat(), 4).join(","));
console.log(stepIt(guarded, 5).join(","), log.join(","));
console.log(drainIt(() => new Set(["p", "q", "p"])).join(","));
console.log(drainIt(function* () { yield 7; yield 8; }).join(","));
console.log(callTwice(() => () => [1.5, 2.5]).join(","));
