// The index a callback or an iterator gives is a number: it divides into fractions.
const xs = [1, 2, 3];
const show = (name: string, ...v: unknown[]): void => { console.log(name, JSON.stringify(v)); };
show("map index", xs.map((_, i) => i / 2)); show("map half", xs.map((x, i) => i * 0.5));
show("filter", xs.filter((_, i) => i / 2 > 0.4)); show("reduce", xs.reduce((a, _, i) => a + i / 2, 0)); show("reduceRight", xs.reduceRight((a, _, i) => a + i / 4, 0));
xs.forEach((_, i) => show("forEach", i / 2)); show("findIndex", xs.findIndex((_, i) => i / 2 === 0.5)); show("some", xs.some((_, i) => i / 2 === 0.5), xs.every((_, i) => i / 2 < 0.9));
show("from", Array.from({ length: 3 }, (_, i) => i / 2)); show("from list", Array.from(xs, (x, i) => i / 2)); show("flatMap", xs.flatMap((_, i) => [i / 2]));
show("assigned", xs.map((_, i) => { let j = i; j /= 2; return j; })); show("carry", xs.map((_, i) => { const d = i / 2; return d + 0.25; }));
for (const [i, v] of xs.entries()) show("entries", i / 2, v); for (const i of xs.keys()) show("keys", i / 2);
for (const [i, v] of [...xs].entries()) show("fresh entries", i / 2, v); for (const i of [4, 5, 6].map((x) => x + 1).keys()) show("fresh keys", i / 2); for (const [i, v] of [4, 5].entries()) show("literal entries", i / 2, v);
for (const i of Array(3).keys()) show("array keys", i / 2); show("keys spread", [...Array(3).keys()].map((k) => k / 2));
function* g(): Generator<number> { yield 1; yield 2; } for (const [i, v] of [...g()].entries()) show("generator entries", i / 2, v); for (const i of [...g()].keys()) show("generator keys", i / 2);
show("parse", parseInt("15", 10) / 2, parseInt("15") / 2, Number("7") / 2, "abc".length / 2, "abcd".indexOf("d") / 2, "abc".charCodeAt(1) / 4, "abc".codePointAt(1)! / 4);
show("replace", "a-b-c".replace(/b/, (_m, offset: number) => String(offset / 4)), "ab".split("").map((c, i) => c + i / 2)); const m = /b/.exec("ab")!; show("index", m.index / 2); const r = /a/g; r.exec("xa"); show("lastIndex", r.lastIndex / 4);
show("sort", [3, 1, 2].sort((a, b) => (a - b) / 2)); show("map size", new Map([[1, 1]]).size / 2, new Set([1, 2, 3]).size / 2); show("string iter", [..."abc"].map((_, i) => i / 2)); new Map([["a", 3]]).forEach((v) => show("map forEach", v / 2));
show("math", Math.floor(7.5) / 2, Math.trunc(7.5) / 2, Math.round(2.5) / 2, Math.sign(-3) / 2, (7 | 0) / 2, (7 >>> 0) / 2, ~~7 / 2, Math.clz32(1) / 2, Math.imul(3, 5) / 2);
export {};
