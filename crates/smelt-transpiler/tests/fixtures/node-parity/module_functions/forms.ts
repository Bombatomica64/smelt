// Named, generic, rest, default and generator function expressions; arrows behind a cast or a condition.
let calls = 0;
function run(): string {
  return [fact(5), wrap("a").v, sum(1, 2, 3), greet(), [...upto(3)].join("-"), calls].join(" ");
}
const fact = function self(n: number): number { calls += 1; return n < 2 ? 1 : n * self(n - 1); };
const wrap = function <T>(v: T): { v: T } { calls += 1; return { v }; };
const sum = function (...xs: number[]): number { return xs.reduce((a, b) => a + b, base); };
const greet = function (who: string = "you"): string { return `hi ${who}`; };
const upto = function* (n: number): Generator<number> { for (let i = 0; i < n; i++) yield i; };
const base = 10;
const inferred = function (a: number) { return a * 2 + base; };
function useInferred(): number { return inferred(4); }
console.log(run(), useInferred(), greet("me"));
const wrapped = ((x: number): number => x + base) as (x: number) => number;
const chosen = calls > 3 ? (x: number): number => x * 100 : (x: number): number => x;
const other = wrapped;
function viaWrapped(): string { return `${wrapped(1)} ${chosen(2)} ${other(3)}`; }
console.log(viaWrapped());
const mutates: string[] = [];
const push = function (s: string): void { mutates.push(s); };
function both(): void { push("x"); push("y"); }
both(); push("z");
console.log(mutates.join(","), mutates.length);
export {};
