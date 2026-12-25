// An instance keeps its class wherever its list, map or record is untyped.
class Keyed { toJSON(key: string) { return "k" + key; } }
class Two { a = 1; m() { return this.a; } }
class Bare { n = "x"; }
class Sub extends Two { b = 2; }
class Priv { #p = 1; q = 2; get() { return this.#p; } }
class Gen<T> { v: T; constructor(v: T) { this.v = v; } read() { return this.v; } }
class Empty { run() {} }
console.log({ k: 1, list: [new Keyed()] });
const u: unknown[] = [new Two(), new Bare(), new Sub(), new Priv(), new Gen(3), new Empty()];
console.log(u);
console.log(new Map<string, unknown>([["t", new Two()]]), new Set<unknown>([new Sub()]));
const pushed: unknown[] = []; pushed.push(new Two(), new Empty()); console.log(pushed);
const typed = [new Two(), new Two()]; const wide: unknown = typed; console.log(wide, typed);
const inner: { x: unknown } = { x: [new Sub()] }; console.log(inner);
console.log([...u.slice(0, 2)], { ...(u[0] as object) });
console.log(Object.keys(u[0] as object), Object.keys(u[5] as object), JSON.stringify(u));
console.log(u[0] instanceof Two, u[2] instanceof Two, u[1] instanceof Two, (u[2] as object).constructor.name);
for (const x of wide as unknown[]) console.log(x instanceof Two, "__smelt_class" in (x as object), Object.entries(x as object));
const opt: { t?: Two } = { t: new Two() }; const ou: unknown[] = [opt, [typed], { d: typed }]; console.log(ou[0], ou[1], ou[2]);
