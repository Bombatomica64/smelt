// `==` between an object that may be null and one that may be undefined.
class P {
  n: number;
  constructor(n: number) { this.n = n; }
}
type Step = (x: number) => number;
type Shape = { kind: "round"; r: number } | { kind: "flat"; w: number };
function classes(a: P | null, b: P | undefined, c: P | null | undefined): void {
  console.log(a == b, a != b, a == c, c == b, a === b, a === c, c === b);
}
const p = new P(1);
classes(null, undefined, null);
classes(null, undefined, undefined);
classes(p, p, p);
classes(p, new P(1), null);
function lists(a: number[] | null, b: number[] | undefined): void { console.log(a == b, a != b, a === b); }
const xs = [1];
lists(null, undefined);
lists(xs, xs);
lists(xs, [1]);
lists(null, xs);
function functions(a: Step | null, b: Step | undefined, c: Step | null | undefined): void {
  console.log(a == b, a != b, a === b, a == c, c == b, a === c, c === b);
  console.log(a === step, step !== b, c === step, c == step);
}
const step: Step = (x) => x + 1;
functions(null, undefined, null);
functions(step, step, step);
functions(step, (x) => x + 1, undefined);
function unions(a: Shape | null, b: Shape | undefined): void { console.log(a == b, a != b, a === b); }
const round: Shape = { kind: "round", r: 1 };
unions(null, undefined);
unions(round, round);
unions(round, { kind: "round", r: 1 });
unions(null, round);
function maps(a: Map<string, P> | null, b: Map<string, P> | undefined): void { console.log(a == b, a != b, a === b); }
const map = new Map([["p", p]]);
maps(null, undefined);
maps(map, map);
maps(map, new Map([["p", p]]));
function bounded<T extends P>(a: T | null, b: T | undefined): void { console.log(a == b, a != b, a === b, a !== b); }
bounded<P>(null, undefined);
bounded(p, p);
bounded(p, new P(1));
bounded(null, p);
function open<T>(a: T | null, b: T | undefined): void { console.log(a == b, a != b, a === b, a !== b); }
open<P>(null, undefined);
open(p, p);
open(p, new P(1));
open(xs, [1]);
open(step, step);
open(1, 1);
open<string>(null, "");
function same<T>(a: T, b: T): void { console.log(a == b, a != b, a === b, a == null); }
same(p, p);
same(p, new P(1));
same(xs, [1]);
same(NaN, NaN);
same<unknown>("1", 1);
same<P | undefined>(undefined, undefined);
