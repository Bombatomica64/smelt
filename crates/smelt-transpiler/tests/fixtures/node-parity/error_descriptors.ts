// The own `stack` of an error is an accessor, and a `DOMException` has a code by its name.
const show = (label: string, d: PropertyDescriptor | undefined): void => {
  console.log(label, d === undefined ? "none" : [Object.keys(d).join(), typeof d.get, typeof d.set, typeof d.value, d.writable, d.enumerable, d.configurable].join(" "));
};
const e = new Error("d");
show("new", Object.getOwnPropertyDescriptor(e, "stack"));
e.stack = "mine"; show("set", Object.getOwnPropertyDescriptor(e, "stack")); console.log(e.stack);
const r = new TypeError("r"); show("reflect", Reflect.getOwnPropertyDescriptor(r, "stack"));
const all = Object.getOwnPropertyDescriptors(new RangeError("a")); console.log(Object.keys(all).join()); show("all", all.stack);
class Own extends Error { code = 1; } const o = new Own("o"); show("class", Object.getOwnPropertyDescriptor(o, "stack")); show("code", Object.getOwnPropertyDescriptor(o, "code"));
show("message", Object.getOwnPropertyDescriptor(e, "message"));
const d = new Error("x"); delete d.stack; show("deleted", Object.getOwnPropertyDescriptor(d, "stack"));
const f = new Error("f"); Object.defineProperty(f, "stack", { value: "fixed", configurable: true }); show("defined", Object.getOwnPropertyDescriptor(f, "stack")); console.log(f.stack);
show("dom", Object.getOwnPropertyDescriptor(new DOMException("m", "AbortError"), "stack"));
const u: any = new Error("any"); show("any", Object.getOwnPropertyDescriptor(u, "stack"));
const g = Object.getOwnPropertyDescriptor(u, "stack")!; console.log(g.get?.call(u).split("\n")[0]); g.set?.call(u, "through"); console.log(u.stack);
show("plain", Object.getOwnPropertyDescriptor({ stack: "s" }, "stack"));
try { JSON.parse("{"); } catch (x) { show("caught", Object.getOwnPropertyDescriptor(x as Error, "stack")); }
console.log(new DOMException("dm", "NotFoundError").code, new DOMException("dm", "AbortError").code, new DOMException("dm").code, new DOMException("dm", "Other").code);
const nf = new DOMException("dm", "NotFoundError"); console.log("code" in nf, Object.keys(nf).length, Object.hasOwn(nf, "code"));
try { AbortSignal.abort().throwIfAborted(); } catch (x) { if (x instanceof DOMException) console.log(x.code, x.name); }
try { structuredClone(() => 1); } catch (x) { console.log((x as DOMException).code); }
const pairs = Object.entries(Object.getOwnPropertyDescriptors(new Error("p"))).map(([k, v]) => k + ":" + ("value" in v)).join(); console.log(pairs);
const target: any = Object.defineProperties({}, Object.getOwnPropertyDescriptors(new Error("moved"))); console.log(target.message, Object.keys(target).length);
const own = new Own("live"); const gs = Object.getOwnPropertyDescriptor(own, "stack")!; gs.set!.call(own, "w"); console.log(own.stack, gs.get!.call(own));
const h = new Error("h"); Object.defineProperty(h, "stack", { enumerable: false }); show("unchanged", Object.getOwnPropertyDescriptor(h, "stack")); console.log(h.stack!.split("\n")[0]);
const w = new Error("w"); Object.defineProperty(w, "stack", { value: "v", writable: true }); show("writable", Object.getOwnPropertyDescriptor(w, "stack")); w.stack = "z"; console.log(w.stack, Object.keys(w).length);
