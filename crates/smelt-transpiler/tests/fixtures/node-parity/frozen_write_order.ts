/** The value is evaluated, and only then is the write refused. */
function t(f: () => void): string { try { f(); return "ok"; } catch (e) { return (e as Error).message; } }
const o = Object.freeze({ a: 1 }) as { a: number };
const l = Object.freeze([1, 2]) as number[];
const x = Object.freeze({ a: 1 }) as any;
let n = 0;
function next(): number { n++; return n; }
console.log(t(() => { o.a = next(); }), n, t(() => { l[0] = next(); }), n, t(() => { x.a = next(); }), n, t(() => { l.push(next()); }), n);
console.log(t(() => { o["a"] += next(); }), n);
console.log(t(() => { l[next() * 0] = 3; }), n);
export {};
