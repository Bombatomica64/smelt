const seen: string[] = [];
const full = (a: number, b?: string): string => { seen.push(a + ":" + b); return a + ":" + b; };
const list: ((a: number, b?: string) => string)[] = [full];
function narrowed(fs: ((a: number) => string)[]): unknown[] { const out: unknown[] = []; for (const f of fs) out.push(f); return out; }
for (const f of narrowed(list)) if (typeof f === "function") f(1, "b");
console.log(seen.join());
function same(fs: ((a: number) => unknown)[], f: unknown): boolean { return fs[0] === f; }
console.log(same(list, full));
async function later(n: number): Promise<number> { seen.push("start" + n); return n; }
const jobs: ((n: number) => Promise<number>)[] = [later];
function begin(fs: ((n: number) => Promise<unknown>)[]): Promise<unknown>[] { return fs.map((f) => f(3)); }
const started = begin(jobs);
console.log(seen.join());
Promise.all(started).then((v) => console.log(String(v)));
const boom: (() => number)[] = [() => { throw new Error("no"); }];
function calm(fs: (() => unknown)[]): string { try { fs[0](); return "none"; } catch (e) { return (e as Error).message; } }
console.log(calm(boom));
