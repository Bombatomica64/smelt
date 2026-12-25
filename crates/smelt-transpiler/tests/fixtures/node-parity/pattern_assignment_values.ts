// The value of a pattern assignment, and patterns over other iterables and globals.
let shared = 0, other = "";
function set(): void { [shared, other = "none"] = [1] as unknown as [number, string?]; ({ shared } = { shared: shared + 1 }); }
set(); console.log(shared, other);
function parts(text: string): string { let head: string, tail: string; [head, tail = "-"] = text.split(":"); return `${head}/${tail}`; }
console.log(parts("a:b"), parts("c"));
let a = 0, b = 0;
const all = ([a, b] = [3, 4]); console.log(a, b, all);
const taken = ({ a } = { a: 7 }); console.log(a, taken);
function* count(): Generator<number> { let i = 0; while (true) yield i++; }
[a, , b] = count(); console.log(a, b);
let first: string | undefined, more: string[]; [first, ...more] = new Set(["x", "y", "z"]); console.log(first, more);
class Point { x = 0; y = 0; move(to: { x?: number; y?: number }): this { ({ x: this.x = 1, y: this.y = 2 } = to); return this; } }
console.log(new Point().move({ y: 9 }), new Point().move({ x: 5 }));
function swap<T>(xs: T[], i: number, j: number): T[] { [xs[i], xs[j]] = [xs[j], xs[i]]; return xs; }
console.log(swap([1, 2, 3], 0, 2), swap(["p", "q"], 0, 1));
const pair: [number, string] = [1, "one"]; let n = 0, s = ""; [n, s] = pair; console.log(n, s);
const calls: string[] = []; const say = (t: string): string => { calls.push(t); return t; };
({ [say("k")]: s = say("default") } = {} as Record<string, string>); console.log(s, calls);
export {};
