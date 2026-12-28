// Accessors of a class instance written and read through `any`.
class MyErr extends Error { code = 1; constructor(m: string) { super(m); this.name = "MyErr"; } bump(): void { this.code++; this.message = "new"; } }
const e: any = new MyErr("old"); console.log(e.code, e.message, e.name, e instanceof Error, String(e)); e.bump(); console.log(e.code, e.message, String(e));
class T { private _v = 1; log: string[] = []; get v(): number { return this._v; } set v(n: number) { this._v = n; this.log.push("set" + n); } get ro(): string { return "ro" + this._v; } }
class U extends T { override get v(): number { return super.v * 10; } override set v(n: number) { super.v = n + 1; } }
const t: any = new T(); t.v = 5; t["v"] = 6; console.log(t.v, t.ro, t.log.join(), Object.keys(t).join());
try { t.ro = "x"; console.log("no throw"); } catch (x) { console.log((x as Error).name, (x as Error).message); }
const u: any = new U(); u.v = 1; console.log(u.v, u.log.join(), u.ro);
class W { set only(n: number) { console.log("only", n); } }
const w: any = new W(); w.only = 3; console.log(w.only, Object.keys(w).length);
class C { count = 0; inc = (): void => { this.count++; }; get cur(): number { return this.count; } h: (n: number) => number = (n) => n + this.count; }
const c: any = new C(); const inc = c.inc; inc(); c.inc(); console.log(c.count, c.cur, c.h(1), Object.keys(c).join()); c.h = (n: number) => n * 100; console.log(c.h(2)); c.count = 40; console.log(c.cur);
export {};
