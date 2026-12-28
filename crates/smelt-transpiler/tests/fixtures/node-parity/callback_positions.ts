// The index a list operation gives its callback is a position, whatever the callback does with it.
const show = (name: string, ...v: unknown[]): void => { console.log(name, JSON.stringify(v)); };
const text = (v: number | undefined): string => (v === undefined ? "none" : String(v));
const ys = [10, 20, 30];
// The callback shortens its list, or reads another one.
const a = [1, 2, 3, 4]; const seen: string[] = []; a.forEach((_, i) => { a.pop(); seen.push(text(a[i])); }); show("pop", seen, a);
const b = [1, 2, 3, 4]; b.forEach((_, i) => { b.length = 1; show("cut", i, text(b[i]), text(b[i + 1])); });
const c = [1, 2, 3, 4]; show("cut reduce", c.reduce((s, x, i) => { c.length = 2; return s + text(c[i]) + ","; }, ""));
const d = [1, 2, 3, 4]; show("shift", d.filter((_, i) => { d.shift(); return d[i] !== undefined; }), d);
const e = [1, 2, 3, 4]; for (const [i, x] of e.entries()) { e.pop(); show("entries", i, x, text(e[i])); }
const f = [1, 2, 3, 4]; for (const i of f.keys()) { f.pop(); show("keys", i, text(f[i])); }
const h = [1, 2, 3, 4]; show("cut sum", h.reduce((s, x, i) => { h.length = 2; return s + h[i]!; }, 0), h.length); const k = [1, 2, 3, 4]; show("cut filter", k.filter((x, i) => { k.length = 1; return k[i]! + x > 0; }));
const whole: [number, number][] = []; for (const pair of ys.entries()) { pair[0] += 0.5; whole.push(pair); show("pair", pair[0], pair); } show("whole", whole);
// A `finally` runs on each way out, with the callbacks it builds.
function out(xs: number[], n: number): number { let s = 0; try { if (n > 2) return n; if (n > 1) throw new Error("x"); s = 1; } catch { s = 5; } finally { const r = xs.map((x, i) => x + ys[i]!); show("finally", r, xs.map((_, i) => i / 2)); s += r.length; } return s; }
function around(xs: number[], n: number): number[] { for (const k of [1, 2]) { try { if (n === k) continue; if (n > 5) break; } finally { const h = (x: number, i: number): number => (ys[i] ?? 0) + x; show("around", xs.map(h), h(0, 0.5), xs.reduce((a, x, i) => a + x * ys[i]!, 0)); } } return xs; }
for (const n of [0, 2, 3]) show("out", out([1, 2, 3], n)); show("around", around([1, 2], 1), around([1, 2], 9));
show("other", [1, 2, 3, 4, 5].map((_, i) => text(ys[i])), Array.from({ length: 5 }, (_, i) => text(ys[i])));
// Below zero.
show("before", ys.map((_, i) => text(ys[i - 1])), ys.map((_, i) => text(ys[i - 5])), ys.map((_, i) => i - 5), ys.map((_, i) => 0 - i));
show("negated", ys.map((_, i) => Object.is(-i, -0)), ys.map((_, i) => 1 / -i), ys.map((_, i) => 1 / (i * -1)), ys.map((_, i) => Math.abs(i - 1)));
show("entries below", [...ys.entries()].map(([i]) => i - 1)); for (const [i] of ys.entries()) show("loop", i - 1, Object.is(-i, -0), text(ys[i - 1]), i / 4);
// The callback assigns its index.
show("down", ys.map((_, i) => { i--; return [i, text(ys[i])]; })); show("half", ys.map((_, i) => { i += 0.5; return [i, text(ys[i])]; }));
show("twice", ys.map((_, i) => { i *= 2; return [i, text(ys[i]), i / 3]; })); show("chosen", ys.map((x, i) => { if (x > 10) i = x / 4; return [i, text(ys[i])]; }));
show("loop down", ys.map((_, i) => { let n = 0; while (i >= 0) { n += ys[i]!; i--; } return [n, i]; })); show("nothing", ys.map((_, i) => { i = NaN; return [i, text(ys[i])]; }));
for (let [i, x] of ys.entries()) { i += 0.5; x -= i; show("own copy", i, x); } for (let i of ys.keys()) { i -= 2; show("own key", i, text(ys[i])); }
// The closure has another use.
function uses(): void {
const g = (x: number, i: number): number => (ys[i] ?? 0) + x + i / 2; show("called", ys.map(g), g(0, 0.5), g(1, 1.5));
const stored = (x: number, i: number): number => (ys[i] ?? 0) + i; const held = { stored }; show("stored", ys.map(stored), held.stored(0, 0.5));
const run = (h: (x: number, i: number) => number): number => h(0, 0.5); const both = (x: number, i: number): number => (ys[i] ?? 0) + i; show("handed on", ys.map(both), run(both), ys.map(both));
const loose = (x: number, i: number): number => (ys[i] ?? 0) + i; const any: any = loose; show("untyped", ys.map(loose), any(0, 0.5));
const late = (x: number, i: number): number => (ys[i] ?? 0) + i; const later = (): number => late(0, 0.5); show("captured", ys.map(late), later());
}
uses(); function named(x: number, i: number): number { return (ys[i] ?? 0) + i; } show("named", ys.map(named), named(0, 0.5), ys.filter(named)); function only(x: number, i: number): number { return (ys[i] ?? 0) + i; } show("only", ys.map(only));
// The accumulator is any number.
show("sums", ys.reduce((s, x, i) => s / 2 + i, 0.5), ys.reduceRight((s, x, i) => s / 2 + i, 0.5), ys.reduce((s, _, i) => s + i / 2), ys.reduceRight((s, _, i) => s + ys[i]! / 4));
show("position", ys.reduce((at, _, i) => text(ys[at]) === "none" ? i : at + 0.5, 0), [1].reduce((s, _, i) => s + i, 0.25), ([] as number[]).reduce((s, _, i) => s + i, 0.25));
// Nested callbacks, and an index that outlives its call.
show("nested", ys.map((_, i) => ys.map((_, j) => ys[i]! + ys[j]! + (i - j) / 2))); const kept: (() => number)[] = []; ys.forEach((_, i) => kept.push(() => i / 2 + ys[i]!)); show("kept", kept.map((k) => k()));
for (const [i] of ys.entries()) kept.push(() => i / 4 + ys[i]!); show("kept", kept.map((k) => k())); show("rows", [[1, 2], [3]].flatMap((row, i) => row.map((x, j) => x * i + j)));
show("search", ys.find((_, i) => i === 1), ys.findIndex((_, i) => i === 2), ys.findLast((_, i) => i < 2), ys.findLastIndex((_, i) => i === 0), ys.some((_, i) => i > 2), ys.every((_, i) => i < 3), ys.flatMap((x, i) => (i % 2 === 0 ? [x, i] : [])));
const pairs: [number, string][] = [...["p", "q"].entries()]; pairs[0]![0] = 0.5; show("pairs", pairs);
show("async", "waits"); Promise.all(ys.map(async (x, i) => { await null; return x + ys[i]! + i / 2; })).then((v) => show("async", v));
export {};
