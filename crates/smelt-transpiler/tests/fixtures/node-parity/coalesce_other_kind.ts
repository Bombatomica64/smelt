// `p?.x ?? fallback` where the fallback is another kind of value than `p.x`, may
// be absent itself, or does work: it is the fallback that arrives, and only then.
interface A { kind: "a"; secure: boolean }
interface Lid { side: string; secure: boolean }
interface Box { depth: number; secure: boolean }
interface B { kind: "b"; secure: boolean; name?: string }
const none: any = JSON.parse("null");
function run(label: string, f: () => unknown): void {
  try { console.log(label, f()); } catch (e) { console.log(label, (e as Error).name, (e as Error).message); }
}
function self(p: A | null | undefined): unknown { return p?.secure ?? p; }
function text(p: Lid | Box | null | undefined): string { return "is " + (p?.secure ?? p); }
function plain(p: A): string { return "is " + (p?.secure ?? p); }
function either(p: B | undefined, q: string | null): string { return "" + (p?.secure ?? q); }
function wider(p: B | undefined, q: string | number): string { const r = p?.name ?? q; return typeof r + " " + r; }
function record(p: B | undefined, q: A | null): string { const r = p?.name ?? q; return typeof r === "string" ? r : r === null ? "null" : r.kind; }
function same(p: B | undefined, q: string | undefined): string { return "" + (p?.name ?? q); }
function used(p: A | null): string { return "" + (p?.secure ?? p!.kind); }
function lazily(p: A): string { return "" + (p?.secure ?? p.kind); }
let calls = 0;
function counted(): number { calls += 1; return calls; }
function fails(): number { throw new RangeError("ran"); }
function skipped(p: B | undefined): string { const r = p?.name ?? counted(); return typeof r + " " + r + " " + calls; }
function thrown(p: B | undefined): string { return "" + (p?.name ?? fails()); }
function fresh(p: B | undefined, q: A): string { const r = p?.name ?? q; if (typeof r !== "string") r.kind = "a"; return typeof r === "string" ? r : r.kind + (r === q); }
function chain(p: B | undefined, q: A | null, z: number): string { const r = p?.name ?? q?.secure ?? z; return typeof r + r; }
const a: A = { kind: "a", secure: true };
const b: B = { kind: "b", secure: false, name: "bo" };
const c: B = { kind: "b", secure: true };
run("self", () => [self(a), self(null), self(undefined)]);
run("text", () => [text({ side: "s", secure: true }), text(null), text(undefined), text({ depth: 1, secure: false })]);
run("plain", () => plain(a));
run("plain null", () => plain(none));
run("either", () => [either(b, "q"), either(undefined, "q"), either(undefined, null)]);
run("wider", () => [wider(b, 1), wider(c, 1), wider(undefined, "z"), wider(undefined, 0)]);
run("record", () => [record(b, a), record(c, a), record(undefined, null)]);
run("same", () => [same(b, "q"), same(c, "q"), same(undefined, undefined)]);
run("used", () => used(a));
run("used null", () => used(null));
run("lazily", () => lazily(a));
run("lazily null", () => lazily(none));
run("skipped", () => [skipped(b), skipped(c), skipped(undefined)]);
run("thrown", () => thrown(b));
run("thrown absent", () => thrown(c));
run("fresh", () => [fresh(b, a), fresh(c, a)]);
run("chain", () => [chain(b, a, 1), chain(c, a, 1), chain(c, null, 1)]);
