const p: [number, number] = [1, 2];
const q = p;
p[0] = 7;
console.log(q[0], q.concat([9]).join(), q.includes(7), q.indexOf(2));
const pairs: [string, number][] = [["a", 1], ["b", 2]];
const firstPair = pairs[0];
firstPair[1] = 10;
console.log(pairs.flat().join(), Object.fromEntries(pairs), new Map(pairs).get("a"));
const swap = (t: [string, number], by: (n: number) => number): void => { t[1] = by(t[1]); };
pairs.forEach((t) => swap(t, (n) => n + 1));
console.log(JSON.stringify(pairs), firstPair === pairs[0]);
const table: Record<string, [string, number]> = { one: firstPair };
table.one[0] = "renamed";
console.log(firstPair[0], table);
const seen = new Set<[string, number]>([firstPair]);
console.log(seen.has(pairs[0]), seen.has(["renamed", 11]), seen.size);
function first<T>(xs: T[]): T { return xs[0]; }
first(pairs)[1] = 77;
console.log(firstPair[1]);
function pick<T, K extends keyof T>(x: T, k: K): T[K] { return x[k]; }
console.log(pick(firstPair, 1) + 1);
let current: [string, number] | null = null;
function open(t: [string, number]): void { current = t; }
open(firstPair);
current![1]++;
console.log(firstPair[1], current === firstPair);
const [x, y] = [...firstPair];
console.log(x.length + y);
const copy: [string, number] = [...firstPair];
copy[1] = 0;
console.log(firstPair[1], copy[1], copy === firstPair);
const frozen: readonly [number, number] = p;
console.log(frozen[0], frozen === p);
type Named = [name: string, size: number];
const named: Named = firstPair;
named[1] = 5;
console.log(firstPair);
console.log(p[1], p.length);
