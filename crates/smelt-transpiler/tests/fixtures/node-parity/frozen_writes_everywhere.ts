/** A frozen object refuses a write whatever its static type and whatever names the property;
 *  one that is not frozen takes it. */
function t(f: () => unknown): string { try { const r = f(); return "ok " + JSON.stringify(r); } catch (e) { return (e as Error).name + ": " + (e as Error).message; } }
interface P { x: number; y?: number }
class Acc { private _v = 1; tag = "t"; get v() { return this._v; } set v(n: number) { this._v = n; } }
type Shape = { kind: "a"; n: number } | { kind: "b"; s: string; n: number };
function setN(s: Shape, n: number) { s.n = n; return s.n; }
function put<T extends { x: number }>(o: T, v: number) { o.x = v; return o.x; }
function setKey<K extends keyof P>(o: P, k: K, v: number) { o[k] = v; return o[k]; }
function lists(xs: number[] | string[]) { xs.length = 1; return xs.length; }
const p: P = Object.freeze({ x: 1 }) as P;
const open: P = { x: 1 };
const sealed: P = Object.seal({ x: 1 } as P);
const fixed: P = Object.preventExtensions({ x: 1 } as P);
const a: Shape = Object.freeze({ kind: "a", n: 1 }) as Shape;
const b: Shape = { kind: "b", s: "q", n: 1 };
console.log(t(() => setN(a, 5)), "|", t(() => setN(b, 5)), "|", t(() => put(p, 3)), "|", t(() => put(open, 3)));
console.log(t(() => setKey(p, "x", 4)), "|", t(() => setKey(p, "y", 4)), "|", t(() => setKey(open, "y", 4)), "|", t(() => setKey(sealed, "x", 4)), "|", t(() => setKey(sealed, "y", 4)), "|", t(() => setKey(fixed, "y", 4)));
const acc = Object.freeze(new Acc()) as Acc;
console.log(t(() => { acc.v = 9; return acc.v; }), "|", t(() => { (acc as Acc).tag = "z"; }));
console.log(t(() => lists(Object.freeze([1, 2]) as number[])), "|", t(() => lists(["a", "b"])));
const rec: Record<string, number> = { a: 1 }; const fr = Object.freeze({ a: 1 } as Record<string, number>);
console.log(t(() => Object.assign(rec, { b: 2 }, { c: 3 })), "|", t(() => Object.assign(fr, { b: 2 })), "|", t(() => Object.assign(fr, { a: 2 })), "|", t(() => Object.assign(fr, {})), "|", t(() => Object.assign(rec, rec)));
console.log(t(() => Object.assign(p, { x: 2 })), "|", t(() => Object.assign(sealed, { x: 2 })), "|", t(() => Object.assign(sealed, { y: 2 })), "|", t(() => Object.assign(p as any, { x: 2 })));
console.log(t(() => Reflect.deleteProperty(sealed, "x")), JSON.stringify([p, open, sealed]));
const xs = Object.freeze([3, 1, 2]) as number[]; const ys = [3, 1, 2]; let calls = 0; const at = () => { calls++; return 0; };
console.log(t(() => { xs[at()]++; }), "|", t(() => { ys[at()]++; return ys; }), "|", calls, "|", t(() => { [ys[0], ys[1]] = [ys[1]!, ys[0]!]; return ys; }), "|", t(() => { [xs[0], xs[1]] = [1, 2]; }));
console.log(t(() => xs.push(...ys)), "|", t(() => ys.push(...ys)), "|", t(() => ys.unshift(...xs, 1)), "|", t(() => ys.splice(1, 2, ...xs)), "|", t(() => xs.splice(1, 0, ...ys)), "|", t(() => xs.unshift(...ys)));
let done = "";
for (const target of [open, p]) { try { target.x = 8; done += "w"; target.y ??= 2; done += "y"; } catch { done += "c"; } finally { done += "f"; } }
console.log(done, JSON.stringify(open));
const deep = Object.freeze({ inner: { list: [1] as number[] }, n: 1 });
console.log(t(() => { deep.inner.list.push(2); deep.inner.list[0] = 5; return deep; }), "|", t(() => { (deep as any).inner = 1; }));
const grid = [Object.freeze([1, 2]) as number[], [3, 4]];
console.log(t(() => { grid[1]![0] = 9; return grid; }), "|", t(() => { grid[0]![0] = 9; }), "|", t(() => { grid[0] = [0]; return grid; }));
class Self { a = 1; constructor() { Object.freeze(this); } set(n: number) { this.a = n; return this.a; } }
console.log(t(() => new Self().set(4)));
const m = new Map([["k", [1]]]); Object.freeze(m); m.set("z", [2]); console.log(m.size, t(() => { m.get("k")!.push(3); return [...m.values()]; }));
const tu = Object.freeze([1, "a"] as [number, string]) as [number, string]; console.log(t(() => { tu[0] = 4; }));
const u8 = new Uint8Array(2); console.log(t(() => Object.freeze(u8)), t(() => { u8[0] = 7; return u8[0]; }));
const o2: any = Object.freeze({ a: [1] }); console.log(t(() => { o2.a.push(4); return o2; }), "|", t(() => { o2.a = 1; }), "|", t(() => Object.defineProperty(o2, "q", { value: 1 })), "|", t(() => { delete o2.zz; return "none"; }));
export {};
