// `==` between an object that may be null and one that may be undefined.
class P {
  n: number;
  constructor(n: number) { this.n = n; }
}
interface Named { name: string; length: number }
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
function records(a: Named | null, b: Step | undefined): void { console.log(a == b, a != b, a === b); }
records(null, undefined);
records(step, step);
records({ name: "step", length: 1 }, step);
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
