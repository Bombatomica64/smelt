// Every way another text gets into a literal union: each prints what Node does.
type Mode = "fast" | "slow";
interface Car { mode: Mode; n: number }
interface Loose { mode: string }
function t(name: string, f: () => unknown): void { try { console.log(name, f()); } catch (e) { console.log(name, "threw", (e as Error).name); } }
const odd: string = ["odd", "x"][0]!;
t("closure", () => { let mode: Mode = "fast"; const set = (m: string) => { mode = m as Mode; }; set(odd); return mode; });
t("foreach", () => { let mode: Mode = "fast"; [odd].forEach((x) => { mode = x as Mode; }); return mode + (mode as string).length; });
t("any write", () => { const c: Car = { mode: "fast", n: 1 }; (c as any).mode = odd; return c.mode; });
t("assign", () => { const c: Car = { mode: "fast", n: 1 }; Object.assign(c, { mode: odd }); return c.mode; });
t("view", () => { const c: Car = { mode: "fast", n: 1 }; const l: Loose = c; l.mode = odd; return c.mode; });
function put<T, K extends keyof T>(o: T, k: K, v: T[K]): void { o[k] = v; }
t("generic", () => { const c: Car = { mode: "slow", n: 1 }; put(c, "mode", odd as Mode); return c.mode; });
t("tested then changed", () => { let s: string = "fast"; let m: Mode = "slow"; const ch = () => { s = odd; }; if (s === "fast") { ch(); m = s as Mode; } return m; });
t("loop", () => { let s: string = "fast"; let m: Mode = "slow"; for (let i = 0; i < 3; i++) { if (s === "fast" || s === "slow") { if (i === 1) s = odd; m = s as Mode; } } return m; });
t("fallthrough", () => { let m: Mode = "slow"; const s: string = odd; switch (s) { case "odd": case "fast": m = s as Mode; break; default: m = "fast"; } return m; });
t("default case", () => { let m: Mode = "slow"; const s: string = odd; switch (s) { case "fast": m = "fast"; break; default: m = s as Mode; } return m; });
t("not equal", () => { let m: Mode = "slow"; const s: string = odd; if (s !== "fast") m = s as Mode; return m; });
t("or number", () => { let m: Mode = "slow"; const s: string = odd; const k = s.length; if (s === "fast" || k === 3) m = s as Mode; return m; });
function dflt(m: Mode = odd as Mode): string { return m; }
t("default param", () => dflt() + dflt("fast"));
function destr({ mode = odd as Mode }: { mode?: Mode }): string { return mode; }
t("destructured", () => destr({}) + destr({ mode: "slow" }));
class Base { mode: Mode = "fast"; set(m: string): void { this.mode = m as Mode; } }
class Sub extends Base { set(m: string): void { super.set(m + "!"); } }
t("class", () => { const s: Base = new Sub(); s.set("fast"); return s.mode; });
class P { constructor(public mode: Mode) {} }
t("ctor", () => new P(odd as Mode).mode);
t("ctor value", () => { const C = P; return new C(odd as Mode).mode; });
const f = (m: Mode): Mode => m; const g: (m: string) => string = f as any;
t("function value", () => g(odd));
function ident(m: Mode): Mode { return m; }
const h = ident as unknown as (m: string) => string;
t("named value", () => h(odd));
t("call", () => ident.call(null, odd as Mode) + ident.apply(null, [odd as Mode]));
t("spread", () => { const a: Loose = { mode: odd }; const c: Car = { ...(a as Car), n: 2 }; return c.mode; });
t("list", () => { const l: Mode[] = ["fast", odd as Mode]; const m: Mode = l[1]!; return m; });
t("map", () => { const l = new Map<string, Mode>([["a", odd as Mode]]); const m: Mode = l.get("a")!; return m; });
t("static", () => { class S { static mode: Mode = "fast"; } (S as any).mode = odd; return S.mode; });
t("clone", () => { const c: Car = { mode: "fast", n: 1 }; (c as any)["mo" + "de"] = odd; return structuredClone(c).mode; });
t("rest", () => { const { n, ...r } = { mode: odd as Mode, n: 1 } as Car; const m: Mode = r.mode; return m + n; });
t("catch", () => { let m: Mode = "fast"; try { throw odd; } catch (e) { m = e as Mode; } return m; });
t("ternary", () => { const m: Mode = (odd.length > 2 ? odd : "fast") as Mode; return m; });
t("nullish", () => { const x: string | undefined = odd; const m: Mode = (x ?? "fast") as Mode; return m; });
t("logical", () => { let m: Mode = "fast"; m &&= odd as Mode; return m; });
t("concat", () => { let m: Mode = "fast"; m = (m + "!") as Mode; return m; });
export {};
