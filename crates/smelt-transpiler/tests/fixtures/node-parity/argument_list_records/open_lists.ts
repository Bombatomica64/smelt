// A record whose list one use leaves open, or whose maker counts its arguments.
interface Open<A extends unknown[]> { run: (...args: A) => number; mix: (n: number, ...args: A) => number }
function open<A extends unknown[]>(f: (...args: A) => number): Open<A> { return { run: (...args) => f(...args), mix: (n, ...args) => n + f(...args) }; }
const o = open((a: number, b: string) => a + b.length);
console.log(o.run(1, "xyz"), o.mix(10, 1, "xyz"));
const p: Open<number[]> = open((...ns: number[]) => ns.length);
console.log(p.run(), p.run(1, 2, 3), p.mix(100, 1));
const opt = open((a: number, b?: string) => a + (b === undefined ? 0 : b.length));
console.log(opt.run(1), opt.run(1, "ab"), opt.run(1, undefined));
function counted<A extends any[]>(f: (...args: A) => void): { call: (...args: A) => number } { return { call: (...args) => { f(...args); return args.length; } }; }
const c = counted((a: number, b?: number) => { console.log(a, b); });
console.log(c.call(1), c.call(1, 2), c.call(1, undefined));
console.log(o.run.length);
export {};
