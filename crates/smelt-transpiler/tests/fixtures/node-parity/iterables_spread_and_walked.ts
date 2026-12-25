// Every iterable is spread into `Math.max`, and a union with a Set or Map is walked as the member it holds.
const xs = [1, 5];
const ys = new Set([9, 2]);
const a: any = [3, 8];
const g = function* () {
  yield 11;
  yield 4;
};
console.log(
  Math.max(...xs, ...ys),
  Math.min(0, ...ys),
  Math.max(...a, 6),
  Math.max(...g()),
  Math.min(...ys, ...a, 1),
);
const u = (b: boolean): Set<number> | number[] => (b ? new Set([1, 2]) : [3]);
let t = 0;
for (const x of u(true)) t += x;
for (const x of u(false)) t += x;
console.log(t, [...u(true)].length, Math.max(...u(true)));
const m = (b: boolean): Map<string, number> | [string, number][] => (b ? new Map([["a", 1]]) : [["b", 2]]);
for (const [k, v] of m(true)) console.log(k, v);
for (const [k, v] of m(false)) console.log(k, v);
const o = (s?: Set<string>): string => {
  let r = "";
  for (const x of s ?? []) r += x;
  return r;
};
console.log(o(new Set(["p", "q"])), o());
const s: any = new Set(["z"]);
const ts: Set<string> = s;
ts.add("y");
console.log([...s].join(), [...(s as Set<string>)].length);
const log: string[] = [];
class It {
  *[Symbol.iterator](): Generator<number> {
    try {
      yield 1;
      yield 2;
      yield 3;
    } finally {
      log.push("closed");
    }
  }
}
const it: any = new It();
const [p, q] = it;
console.log(p, q, log.join());
const w = (b: boolean): Set<string> | number[] => (b ? new Set(["s"]) : [3]);
for (const x of w(true)) console.log(typeof x);
for (const x of w(false)) console.log(typeof x);
