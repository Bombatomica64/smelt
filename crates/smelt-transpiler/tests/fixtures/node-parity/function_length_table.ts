// The length a function has is the one it was created with, for each kind of function in each
// place it can be read from, through a type that says two.
type Two = (a: number, b: number) => number;
interface Callback { (a: number, b: number): number }
function decl(a: number, b: number): number { return a + b; }
function declDefault(a: number, b = 2): number { return a + b; }
function declOptional(a: number, b?: number): number { return a + (b ?? 0); }
function declRest(...xs: number[]): number { return xs.length; }
function three(a: number, b: number, c: number): number { return a + b + c; }
class Calc { base = 10; add(a: number, b = 1): number { return this.base + a + b; } }
class Holder { f: Two; constructor(f: Two) { this.f = f; } }
const calc = new Calc();
function fewer_local(): string { const f: Two = (a: number) => a; return f.length + " " + f(1, 2); }
console.log("fewer local", fewer_local());
function fewer_own(): string { const k = (a: number) => a; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("fewer own", fewer_own());
function fewer_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g((a: number) => a); }
console.log("fewer argument", fewer_argument());
function fewer_through(): string { const k: Two = (a: number) => a; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("fewer through", fewer_through());
function fewer_result(): string { const g = (): Two => (a: number) => a; const f = g(); return f.length + " " + f(1, 2); }
console.log("fewer result", fewer_result());
function fewer_undef(): string { const g = (some: boolean): Two | undefined => (some ? (a: number) => a : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("fewer undef", fewer_undef());
function fewer_nul(): string { const g = (some: boolean): Two | null => (some ? (a: number) => a : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("fewer nul", fewer_nul());
function fewer_list(): string { const fs: Two[] = [(a: number) => a, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("fewer list", fewer_list());
function fewer_map(): string { const m = new Map<string, Two>(); m.set("x", (a: number) => a); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("fewer map", fewer_map());
function fewer_entry(): string { const r: Record<string, Two> = { x: (a: number) => a }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("fewer entry", fewer_entry());
function fewer_field(): string { const h = new Holder((a: number) => a); return h.f.length + " " + h.f(1, 2); }
console.log("fewer field", fewer_field());
function fewer_record(): string { const o: { f: Two; g?: Two } = { f: (a: number) => a, g: (a: number) => a }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("fewer record", fewer_record());
function fewer_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g((a: number) => a); }
console.log("fewer union", fewer_union());
function fewer_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g((a: number) => a); }
console.log("fewer callable", fewer_callable());
function fewer_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? (a: number) => a : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("fewer callableOptional", fewer_callableOptional());
function none_local(): string { const f: Two = () => 1; return f.length + " " + f(1, 2); }
console.log("none local", none_local());
function none_own(): string { const k = () => 1; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("none own", none_own());
function none_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g(() => 1); }
console.log("none argument", none_argument());
function none_through(): string { const k: Two = () => 1; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("none through", none_through());
function none_result(): string { const g = (): Two => () => 1; const f = g(); return f.length + " " + f(1, 2); }
console.log("none result", none_result());
function none_undef(): string { const g = (some: boolean): Two | undefined => (some ? () => 1 : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("none undef", none_undef());
function none_nul(): string { const g = (some: boolean): Two | null => (some ? () => 1 : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("none nul", none_nul());
function none_list(): string { const fs: Two[] = [() => 1, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("none list", none_list());
function none_map(): string { const m = new Map<string, Two>(); m.set("x", () => 1); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("none map", none_map());
function none_entry(): string { const r: Record<string, Two> = { x: () => 1 }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("none entry", none_entry());
function none_field(): string { const h = new Holder(() => 1); return h.f.length + " " + h.f(1, 2); }
console.log("none field", none_field());
function none_record(): string { const o: { f: Two; g?: Two } = { f: () => 1, g: () => 1 }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("none record", none_record());
function none_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g(() => 1); }
console.log("none union", none_union());
function none_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g(() => 1); }
console.log("none callable", none_callable());
function none_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? () => 1 : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("none callableOptional", none_callableOptional());
function dflt_local(): string { const f: Two = (a: number, b = 2) => a + b; return f.length + " " + f(1, 2); }
console.log("dflt local", dflt_local());
function dflt_own(): string { const k = (a: number, b = 2) => a + b; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("dflt own", dflt_own());
function dflt_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g((a: number, b = 2) => a + b); }
console.log("dflt argument", dflt_argument());
function dflt_through(): string { const k: Two = (a: number, b = 2) => a + b; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("dflt through", dflt_through());
function dflt_result(): string { const g = (): Two => (a: number, b = 2) => a + b; const f = g(); return f.length + " " + f(1, 2); }
console.log("dflt result", dflt_result());
function dflt_undef(): string { const g = (some: boolean): Two | undefined => (some ? (a: number, b = 2) => a + b : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("dflt undef", dflt_undef());
function dflt_nul(): string { const g = (some: boolean): Two | null => (some ? (a: number, b = 2) => a + b : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("dflt nul", dflt_nul());
function dflt_list(): string { const fs: Two[] = [(a: number, b = 2) => a + b, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("dflt list", dflt_list());
function dflt_map(): string { const m = new Map<string, Two>(); m.set("x", (a: number, b = 2) => a + b); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("dflt map", dflt_map());
function dflt_entry(): string { const r: Record<string, Two> = { x: (a: number, b = 2) => a + b }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("dflt entry", dflt_entry());
function dflt_field(): string { const h = new Holder((a: number, b = 2) => a + b); return h.f.length + " " + h.f(1, 2); }
console.log("dflt field", dflt_field());
function dflt_record(): string { const o: { f: Two; g?: Two } = { f: (a: number, b = 2) => a + b, g: (a: number, b = 2) => a + b }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("dflt record", dflt_record());
function dflt_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g((a: number, b = 2) => a + b); }
console.log("dflt union", dflt_union());
function dflt_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g((a: number, b = 2) => a + b); }
console.log("dflt callable", dflt_callable());
function dflt_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? (a: number, b = 2) => a + b : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("dflt callableOptional", dflt_callableOptional());
function rest_local(): string { const f: Two = (...xs: number[]) => xs.length; return f.length + " " + f(1, 2); }
console.log("rest local", rest_local());
function rest_own(): string { const k = (...xs: number[]) => xs.length; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("rest own", rest_own());
function rest_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g((...xs: number[]) => xs.length); }
console.log("rest argument", rest_argument());
function rest_through(): string { const k: Two = (...xs: number[]) => xs.length; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("rest through", rest_through());
function rest_result(): string { const g = (): Two => (...xs: number[]) => xs.length; const f = g(); return f.length + " " + f(1, 2); }
console.log("rest result", rest_result());
function rest_undef(): string { const g = (some: boolean): Two | undefined => (some ? (...xs: number[]) => xs.length : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("rest undef", rest_undef());
function rest_nul(): string { const g = (some: boolean): Two | null => (some ? (...xs: number[]) => xs.length : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("rest nul", rest_nul());
function rest_list(): string { const fs: Two[] = [(...xs: number[]) => xs.length, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("rest list", rest_list());
function rest_map(): string { const m = new Map<string, Two>(); m.set("x", (...xs: number[]) => xs.length); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("rest map", rest_map());
function rest_entry(): string { const r: Record<string, Two> = { x: (...xs: number[]) => xs.length }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("rest entry", rest_entry());
function rest_field(): string { const h = new Holder((...xs: number[]) => xs.length); return h.f.length + " " + h.f(1, 2); }
console.log("rest field", rest_field());
function rest_record(): string { const o: { f: Two; g?: Two } = { f: (...xs: number[]) => xs.length, g: (...xs: number[]) => xs.length }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("rest record", rest_record());
function rest_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g((...xs: number[]) => xs.length); }
console.log("rest union", rest_union());
function rest_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g((...xs: number[]) => xs.length); }
console.log("rest callable", rest_callable());
function rest_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? (...xs: number[]) => xs.length : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("rest callableOptional", rest_callableOptional());
function restAfter_local(): string { const f: Two = (a: number, ...xs: number[]) => a + xs.length; return f.length + " " + f(1, 2); }
console.log("restAfter local", restAfter_local());
function restAfter_own(): string { const k = (a: number, ...xs: number[]) => a + xs.length; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("restAfter own", restAfter_own());
function restAfter_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g((a: number, ...xs: number[]) => a + xs.length); }
console.log("restAfter argument", restAfter_argument());
function restAfter_through(): string { const k: Two = (a: number, ...xs: number[]) => a + xs.length; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("restAfter through", restAfter_through());
function restAfter_result(): string { const g = (): Two => (a: number, ...xs: number[]) => a + xs.length; const f = g(); return f.length + " " + f(1, 2); }
console.log("restAfter result", restAfter_result());
function restAfter_undef(): string { const g = (some: boolean): Two | undefined => (some ? (a: number, ...xs: number[]) => a + xs.length : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("restAfter undef", restAfter_undef());
function restAfter_nul(): string { const g = (some: boolean): Two | null => (some ? (a: number, ...xs: number[]) => a + xs.length : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("restAfter nul", restAfter_nul());
function restAfter_list(): string { const fs: Two[] = [(a: number, ...xs: number[]) => a + xs.length, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("restAfter list", restAfter_list());
function restAfter_map(): string { const m = new Map<string, Two>(); m.set("x", (a: number, ...xs: number[]) => a + xs.length); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("restAfter map", restAfter_map());
function restAfter_entry(): string { const r: Record<string, Two> = { x: (a: number, ...xs: number[]) => a + xs.length }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("restAfter entry", restAfter_entry());
function restAfter_field(): string { const h = new Holder((a: number, ...xs: number[]) => a + xs.length); return h.f.length + " " + h.f(1, 2); }
console.log("restAfter field", restAfter_field());
function restAfter_record(): string { const o: { f: Two; g?: Two } = { f: (a: number, ...xs: number[]) => a + xs.length, g: (a: number, ...xs: number[]) => a + xs.length }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("restAfter record", restAfter_record());
function restAfter_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g((a: number, ...xs: number[]) => a + xs.length); }
console.log("restAfter union", restAfter_union());
function restAfter_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g((a: number, ...xs: number[]) => a + xs.length); }
console.log("restAfter callable", restAfter_callable());
function restAfter_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? (a: number, ...xs: number[]) => a + xs.length : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("restAfter callableOptional", restAfter_callableOptional());
function optional_local(): string { const f: Two = (a: number, b?: number) => a + (b ?? 0); return f.length + " " + f(1, 2); }
console.log("optional local", optional_local());
function optional_own(): string { const k = (a: number, b?: number) => a + (b ?? 0); const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("optional own", optional_own());
function optional_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g((a: number, b?: number) => a + (b ?? 0)); }
console.log("optional argument", optional_argument());
function optional_through(): string { const k: Two = (a: number, b?: number) => a + (b ?? 0); const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("optional through", optional_through());
function optional_result(): string { const g = (): Two => (a: number, b?: number) => a + (b ?? 0); const f = g(); return f.length + " " + f(1, 2); }
console.log("optional result", optional_result());
function optional_undef(): string { const g = (some: boolean): Two | undefined => (some ? (a: number, b?: number) => a + (b ?? 0) : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("optional undef", optional_undef());
function optional_nul(): string { const g = (some: boolean): Two | null => (some ? (a: number, b?: number) => a + (b ?? 0) : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("optional nul", optional_nul());
function optional_list(): string { const fs: Two[] = [(a: number, b?: number) => a + (b ?? 0), (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("optional list", optional_list());
function optional_map(): string { const m = new Map<string, Two>(); m.set("x", (a: number, b?: number) => a + (b ?? 0)); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("optional map", optional_map());
function optional_entry(): string { const r: Record<string, Two> = { x: (a: number, b?: number) => a + (b ?? 0) }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("optional entry", optional_entry());
function optional_field(): string { const h = new Holder((a: number, b?: number) => a + (b ?? 0)); return h.f.length + " " + h.f(1, 2); }
console.log("optional field", optional_field());
function optional_record(): string { const o: { f: Two; g?: Two } = { f: (a: number, b?: number) => a + (b ?? 0), g: (a: number, b?: number) => a + (b ?? 0) }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("optional record", optional_record());
function optional_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g((a: number, b?: number) => a + (b ?? 0)); }
console.log("optional union", optional_union());
function optional_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g((a: number, b?: number) => a + (b ?? 0)); }
console.log("optional callable", optional_callable());
function optional_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? (a: number, b?: number) => a + (b ?? 0) : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("optional callableOptional", optional_callableOptional());
function fnExpr_local(): string { const f: Two = function (a: number, b = 3): number { return a * b; }; return f.length + " " + f(1, 2); }
console.log("fnExpr local", fnExpr_local());
function fnExpr_own(): string { const k = function (a: number, b = 3): number { return a * b; }; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("fnExpr own", fnExpr_own());
function fnExpr_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g(function (a: number, b = 3): number { return a * b; }); }
console.log("fnExpr argument", fnExpr_argument());
function fnExpr_through(): string { const k: Two = function (a: number, b = 3): number { return a * b; }; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("fnExpr through", fnExpr_through());
function fnExpr_result(): string { const g = (): Two => function (a: number, b = 3): number { return a * b; }; const f = g(); return f.length + " " + f(1, 2); }
console.log("fnExpr result", fnExpr_result());
function fnExpr_undef(): string { const g = (some: boolean): Two | undefined => (some ? function (a: number, b = 3): number { return a * b; } : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("fnExpr undef", fnExpr_undef());
function fnExpr_nul(): string { const g = (some: boolean): Two | null => (some ? function (a: number, b = 3): number { return a * b; } : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("fnExpr nul", fnExpr_nul());
function fnExpr_list(): string { const fs: Two[] = [function (a: number, b = 3): number { return a * b; }, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("fnExpr list", fnExpr_list());
function fnExpr_map(): string { const m = new Map<string, Two>(); m.set("x", function (a: number, b = 3): number { return a * b; }); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("fnExpr map", fnExpr_map());
function fnExpr_entry(): string { const r: Record<string, Two> = { x: function (a: number, b = 3): number { return a * b; } }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("fnExpr entry", fnExpr_entry());
function fnExpr_field(): string { const h = new Holder(function (a: number, b = 3): number { return a * b; }); return h.f.length + " " + h.f(1, 2); }
console.log("fnExpr field", fnExpr_field());
function fnExpr_record(): string { const o: { f: Two; g?: Two } = { f: function (a: number, b = 3): number { return a * b; }, g: function (a: number, b = 3): number { return a * b; } }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("fnExpr record", fnExpr_record());
function fnExpr_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g(function (a: number, b = 3): number { return a * b; }); }
console.log("fnExpr union", fnExpr_union());
function fnExpr_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g(function (a: number, b = 3): number { return a * b; }); }
console.log("fnExpr callable", fnExpr_callable());
function fnExpr_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? function (a: number, b = 3): number { return a * b; } : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("fnExpr callableOptional", fnExpr_callableOptional());
function decl_local(): string { const f: Two = decl; return f.length + " " + f(1, 2); }
console.log("decl local", decl_local());
function decl_own(): string { const k = decl; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("decl own", decl_own());
function decl_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g(decl); }
console.log("decl argument", decl_argument());
function decl_through(): string { const k: Two = decl; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("decl through", decl_through());
function decl_result(): string { const g = (): Two => decl; const f = g(); return f.length + " " + f(1, 2); }
console.log("decl result", decl_result());
function decl_undef(): string { const g = (some: boolean): Two | undefined => (some ? decl : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("decl undef", decl_undef());
function decl_nul(): string { const g = (some: boolean): Two | null => (some ? decl : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("decl nul", decl_nul());
function decl_list(): string { const fs: Two[] = [decl, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("decl list", decl_list());
function decl_map(): string { const m = new Map<string, Two>(); m.set("x", decl); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("decl map", decl_map());
function decl_entry(): string { const r: Record<string, Two> = { x: decl }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("decl entry", decl_entry());
function decl_field(): string { const h = new Holder(decl); return h.f.length + " " + h.f(1, 2); }
console.log("decl field", decl_field());
function decl_record(): string { const o: { f: Two; g?: Two } = { f: decl, g: decl }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("decl record", decl_record());
function decl_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g(decl); }
console.log("decl union", decl_union());
function decl_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g(decl); }
console.log("decl callable", decl_callable());
function decl_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? decl : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("decl callableOptional", decl_callableOptional());
function declDefault_local(): string { const f: Two = declDefault; return f.length + " " + f(1, 2); }
console.log("declDefault local", declDefault_local());
function declDefault_own(): string { const k = declDefault; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("declDefault own", declDefault_own());
function declDefault_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g(declDefault); }
console.log("declDefault argument", declDefault_argument());
function declDefault_through(): string { const k: Two = declDefault; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("declDefault through", declDefault_through());
function declDefault_result(): string { const g = (): Two => declDefault; const f = g(); return f.length + " " + f(1, 2); }
console.log("declDefault result", declDefault_result());
function declDefault_undef(): string { const g = (some: boolean): Two | undefined => (some ? declDefault : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("declDefault undef", declDefault_undef());
function declDefault_nul(): string { const g = (some: boolean): Two | null => (some ? declDefault : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("declDefault nul", declDefault_nul());
function declDefault_list(): string { const fs: Two[] = [declDefault, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("declDefault list", declDefault_list());
function declDefault_map(): string { const m = new Map<string, Two>(); m.set("x", declDefault); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("declDefault map", declDefault_map());
function declDefault_entry(): string { const r: Record<string, Two> = { x: declDefault }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("declDefault entry", declDefault_entry());
function declDefault_field(): string { const h = new Holder(declDefault); return h.f.length + " " + h.f(1, 2); }
console.log("declDefault field", declDefault_field());
function declDefault_record(): string { const o: { f: Two; g?: Two } = { f: declDefault, g: declDefault }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("declDefault record", declDefault_record());
function declDefault_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g(declDefault); }
console.log("declDefault union", declDefault_union());
function declDefault_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g(declDefault); }
console.log("declDefault callable", declDefault_callable());
function declDefault_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? declDefault : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("declDefault callableOptional", declDefault_callableOptional());
function declOptional_local(): string { const f: Two = declOptional; return f.length + " " + f(1, 2); }
console.log("declOptional local", declOptional_local());
function declOptional_own(): string { const k = declOptional; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("declOptional own", declOptional_own());
function declOptional_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g(declOptional); }
console.log("declOptional argument", declOptional_argument());
function declOptional_through(): string { const k: Two = declOptional; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("declOptional through", declOptional_through());
function declOptional_result(): string { const g = (): Two => declOptional; const f = g(); return f.length + " " + f(1, 2); }
console.log("declOptional result", declOptional_result());
function declOptional_undef(): string { const g = (some: boolean): Two | undefined => (some ? declOptional : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("declOptional undef", declOptional_undef());
function declOptional_nul(): string { const g = (some: boolean): Two | null => (some ? declOptional : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("declOptional nul", declOptional_nul());
function declOptional_list(): string { const fs: Two[] = [declOptional, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("declOptional list", declOptional_list());
function declOptional_map(): string { const m = new Map<string, Two>(); m.set("x", declOptional); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("declOptional map", declOptional_map());
function declOptional_entry(): string { const r: Record<string, Two> = { x: declOptional }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("declOptional entry", declOptional_entry());
function declOptional_field(): string { const h = new Holder(declOptional); return h.f.length + " " + h.f(1, 2); }
console.log("declOptional field", declOptional_field());
function declOptional_record(): string { const o: { f: Two; g?: Two } = { f: declOptional, g: declOptional }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("declOptional record", declOptional_record());
function declOptional_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g(declOptional); }
console.log("declOptional union", declOptional_union());
function declOptional_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g(declOptional); }
console.log("declOptional callable", declOptional_callable());
function declOptional_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? declOptional : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("declOptional callableOptional", declOptional_callableOptional());
function declRest_local(): string { const f: Two = declRest; return f.length + " " + f(1, 2); }
console.log("declRest local", declRest_local());
function declRest_own(): string { const k = declRest; const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("declRest own", declRest_own());
function declRest_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g(declRest); }
console.log("declRest argument", declRest_argument());
function declRest_through(): string { const k: Two = declRest; const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("declRest through", declRest_through());
function declRest_result(): string { const g = (): Two => declRest; const f = g(); return f.length + " " + f(1, 2); }
console.log("declRest result", declRest_result());
function declRest_undef(): string { const g = (some: boolean): Two | undefined => (some ? declRest : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("declRest undef", declRest_undef());
function declRest_nul(): string { const g = (some: boolean): Two | null => (some ? declRest : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("declRest nul", declRest_nul());
function declRest_list(): string { const fs: Two[] = [declRest, (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("declRest list", declRest_list());
function declRest_map(): string { const m = new Map<string, Two>(); m.set("x", declRest); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("declRest map", declRest_map());
function declRest_entry(): string { const r: Record<string, Two> = { x: declRest }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("declRest entry", declRest_entry());
function declRest_field(): string { const h = new Holder(declRest); return h.f.length + " " + h.f(1, 2); }
console.log("declRest field", declRest_field());
function declRest_record(): string { const o: { f: Two; g?: Two } = { f: declRest, g: declRest }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("declRest record", declRest_record());
function declRest_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g(declRest); }
console.log("declRest union", declRest_union());
function declRest_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g(declRest); }
console.log("declRest callable", declRest_callable());
function declRest_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? declRest : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("declRest callableOptional", declRest_callableOptional());
function bound_local(): string { const f: Two = three.bind(null, 1); return f.length + " " + f(1, 2); }
console.log("bound local", bound_local());
function bound_own(): string { const k = three.bind(null, 1); const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("bound own", bound_own());
function bound_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g(three.bind(null, 1)); }
console.log("bound argument", bound_argument());
function bound_through(): string { const k: Two = three.bind(null, 1); const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("bound through", bound_through());
function bound_result(): string { const g = (): Two => three.bind(null, 1); const f = g(); return f.length + " " + f(1, 2); }
console.log("bound result", bound_result());
function bound_undef(): string { const g = (some: boolean): Two | undefined => (some ? three.bind(null, 1) : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("bound undef", bound_undef());
function bound_nul(): string { const g = (some: boolean): Two | null => (some ? three.bind(null, 1) : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("bound nul", bound_nul());
function bound_list(): string { const fs: Two[] = [three.bind(null, 1), (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("bound list", bound_list());
function bound_map(): string { const m = new Map<string, Two>(); m.set("x", three.bind(null, 1)); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("bound map", bound_map());
function bound_entry(): string { const r: Record<string, Two> = { x: three.bind(null, 1) }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("bound entry", bound_entry());
function bound_field(): string { const h = new Holder(three.bind(null, 1)); return h.f.length + " " + h.f(1, 2); }
console.log("bound field", bound_field());
function bound_record(): string { const o: { f: Two; g?: Two } = { f: three.bind(null, 1), g: three.bind(null, 1) }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("bound record", bound_record());
function bound_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g(three.bind(null, 1)); }
console.log("bound union", bound_union());
function bound_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g(three.bind(null, 1)); }
console.log("bound callable", bound_callable());
function bound_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? three.bind(null, 1) : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("bound callableOptional", bound_callableOptional());
function boundDefault_local(): string { const f: Two = declDefault.bind(null, 1); return f.length + " " + f(1, 2); }
console.log("boundDefault local", boundDefault_local());
function boundDefault_own(): string { const k = declDefault.bind(null, 1); const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("boundDefault own", boundDefault_own());
function boundDefault_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g(declDefault.bind(null, 1)); }
console.log("boundDefault argument", boundDefault_argument());
function boundDefault_through(): string { const k: Two = declDefault.bind(null, 1); const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("boundDefault through", boundDefault_through());
function boundDefault_result(): string { const g = (): Two => declDefault.bind(null, 1); const f = g(); return f.length + " " + f(1, 2); }
console.log("boundDefault result", boundDefault_result());
function boundDefault_undef(): string { const g = (some: boolean): Two | undefined => (some ? declDefault.bind(null, 1) : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("boundDefault undef", boundDefault_undef());
function boundDefault_nul(): string { const g = (some: boolean): Two | null => (some ? declDefault.bind(null, 1) : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("boundDefault nul", boundDefault_nul());
function boundDefault_list(): string { const fs: Two[] = [declDefault.bind(null, 1), (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("boundDefault list", boundDefault_list());
function boundDefault_map(): string { const m = new Map<string, Two>(); m.set("x", declDefault.bind(null, 1)); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("boundDefault map", boundDefault_map());
function boundDefault_entry(): string { const r: Record<string, Two> = { x: declDefault.bind(null, 1) }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("boundDefault entry", boundDefault_entry());
function boundDefault_field(): string { const h = new Holder(declDefault.bind(null, 1)); return h.f.length + " " + h.f(1, 2); }
console.log("boundDefault field", boundDefault_field());
function boundDefault_record(): string { const o: { f: Two; g?: Two } = { f: declDefault.bind(null, 1), g: declDefault.bind(null, 1) }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("boundDefault record", boundDefault_record());
function boundDefault_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g(declDefault.bind(null, 1)); }
console.log("boundDefault union", boundDefault_union());
function boundDefault_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g(declDefault.bind(null, 1)); }
console.log("boundDefault callable", boundDefault_callable());
function boundDefault_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? declDefault.bind(null, 1) : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("boundDefault callableOptional", boundDefault_callableOptional());
function method_local(): string { const f: Two = calc.add.bind(calc); return f.length + " " + f(1, 2); }
console.log("method local", method_local());
function method_own(): string { const k = calc.add.bind(calc); const f: Two = k; return k.length + " " + f.length + " " + (f === k); }
console.log("method own", method_own());
function method_argument(): string { const g = (f: Two): string => f.length + " " + f(1, 2); return g(calc.add.bind(calc)); }
console.log("method argument", method_argument());
function method_through(): string { const k: Two = calc.add.bind(calc); const g = (f: Two): string => f.length + " " + (f === k); return g(k); }
console.log("method through", method_through());
function method_result(): string { const g = (): Two => calc.add.bind(calc); const f = g(); return f.length + " " + f(1, 2); }
console.log("method result", method_result());
function method_undef(): string { const g = (some: boolean): Two | undefined => (some ? calc.add.bind(calc) : undefined); return g(true)?.length + " " + g(false)?.length + " " + g(true)?.(1, 2); }
console.log("method undef", method_undef());
function method_nul(): string { const g = (some: boolean): Two | null => (some ? calc.add.bind(calc) : null); return g(true)?.length + " " + g(true)?.(1, 2); }
console.log("method nul", method_nul());
function method_list(): string { const fs: Two[] = [calc.add.bind(calc), (a, b) => a]; return fs.map((f) => f.length).join() + " " + fs[0]!(1, 2); }
console.log("method list", method_list());
function method_map(): string { const m = new Map<string, Two>(); m.set("x", calc.add.bind(calc)); return m.get("x")!.length + " " + m.get("x")!(1, 2); }
console.log("method map", method_map());
function method_entry(): string { const r: Record<string, Two> = { x: calc.add.bind(calc) }; return r["x"]!.length + " " + r["x"]!(1, 2); }
console.log("method entry", method_entry());
function method_field(): string { const h = new Holder(calc.add.bind(calc)); return h.f.length + " " + h.f(1, 2); }
console.log("method field", method_field());
function method_record(): string { const o: { f: Two; g?: Two } = { f: calc.add.bind(calc), g: calc.add.bind(calc) }; return o.f.length + " " + o.g?.length + " " + o.f(1, 2); }
console.log("method record", method_record());
function method_union(): string { const g = (v: Two | string): string => (typeof v === "string" ? v : v.length + " " + v(1, 2)); return g(calc.add.bind(calc)); }
console.log("method union", method_union());
function method_callable(): string { const g = (f: Callback): string => f.length + " " + f(1, 2); return g(calc.add.bind(calc)); }
console.log("method callable", method_callable());
function method_callableOptional(): string { const g = (some: boolean): Callback | undefined => (some ? calc.add.bind(calc) : undefined); return g(true)?.length + " " + g(false)?.length; }
console.log("method callableOptional", method_callableOptional());
