// A callback that changes the list it walks, which it is given as its last argument.
const show = (name: string, f: () => unknown): void => { try { console.log(name, JSON.stringify(f())); } catch (e) { console.log(name, "threw", String(e)); } };
type W = (all: number[]) => void;
const pop: W = (all) => { all.pop(); }; const push: W = (all) => { if (all.length < 9) all.push(9); }; const splice: W = (all) => { all.splice(0, 1); }; const clear: W = (all) => { all.length = 0; };
const own = (): number[] => { const xs = [1, 2, 3, 4]; return xs; };
show("map literal", () => [1, 2, 3].map((x, i, all) => { all.pop(); return x + i; }).length);
show("map local", () => { const xs = [1, 2, 3, 4]; const r = xs.map((x, i, all) => { all.push(x); return all.length; }); return [r, xs]; });
show("map splice", () => { const xs = [1, 2, 3, 4]; const r: number[] = []; xs.map((x, i, all) => { r.push(x); all.splice(0, 1); return 0; }); return [r, xs]; });
show("map clear", () => { const xs = [1, 2, 3, 4]; const r: number[] = []; xs.map((x, i, all) => { r.push(x); all.length = 0; return 0; }); return [r, xs]; });
show("map set", () => [1, 2, 3].map((x, i, all) => { all[i + 1] = 7; return x; }));
show("filter", () => { const xs = [1, 2, 3, 4]; return [xs.filter((x, i, all) => { all.pop(); return x > 0; }), xs]; });
show("filter literal", () => [1, 2, 3, 4].filter((x, i, all) => { all.push(8); return x > 1; }));
show("forEach", () => { const r: number[] = []; [1, 2, 3, 4].forEach((x, i, all) => { r.push(x); all.pop(); }); return r; });
show("reduce", () => [1, 2, 3, 4].reduce((s, x, i, all) => { all.pop(); return s + x; }, 0)); show("reduce seedless", () => [1, 2, 3, 4].reduce((s, x, i, all) => { all.pop(); return s + x; }));
show("reduceRight", () => [1, 2, 3, 4].reduceRight((s, x, i, all) => { all.length = 1; return s + x; }, 0)); show("reduceRight seedless", () => [1, 2, 3, 4].reduceRight((s, x, i, all) => { all.push(1); return s + x; }));
show("find", () => [1, 2, 3, 4].find((x, i, all) => { all.push(x); return x > 2; })); show("findIndex", () => [1, 2, 3, 4].findIndex((x, i, all) => { all.push(x); return x > 2; }));
show("findLast", () => [1, 2, 3, 4].findLast((x, i, all) => { all.push(x); return x < 3; })); show("findLastIndex", () => [1, 2, 3, 4].findLastIndex((x, i, all) => { all.push(x); return x < 3; }));
show("some", () => [1, 2, 3, 4].some((x, i, all) => { all.pop(); return x > 9; })); show("every", () => [1, 2, 3, 4].every((x, i, all) => { all.splice(1, 1); return x > 0; }));
show("flatMap", () => [1, 2, 3, 4].flatMap((x, i, all) => { all.pop(); return [x, i]; }));
show("sort", () => { const xs = [3, 1, 2]; return [xs.map((x, i, all) => { all.sort(); return x; }), xs]; }); show("reverse", () => [1, 2, 3].map((x, i, all) => { all.reverse(); return x; }));
show("texts", () => ["a", "b", "c"].map((x, i, all) => { all.push(x + x); return x + all.length; })); show("text filter", () => ["a", "b", "c", "d"].filter((x, i, all) => { all.pop(); return x < "z"; }));
for (const [name, w] of [["pop", pop], ["push", push], ["splice", splice], ["clear", clear]] as [string, W][]) {
  show(name + " some", () => { const xs = own(); const r: number[] = []; xs.some((x, i, all) => { r.push(x); w(all); return false; }); return [r, xs]; });
  show(name + " filter", () => { const xs = own(); return [xs.filter((x, i, all) => { w(all); return true; }), xs]; });
  show(name + " reduce", () => { const xs = own(); return [xs.reduce((s, x, i, all) => { w(all); return s * 10 + x; }, 0), xs]; });
}
show("nested", () => [[1, 2], [3, 4]].map((row, i, rows) => row.map((x, j, all) => { all.push(x); rows.push([x]); return x; })));
show("named", () => { function f(x: number, i: number, all: number[]): number { all.push(x); return all.length; } return [1, 2].map(f); });
type Box = { n: number };
const after = (first: Box, all: Box[]): number => { all.pop(); all.push({ n: 9 }, { n: 8 }); return first.n + all.length; };
show("argument", () => { const boxes: Box[] = [{ n: 1 }, { n: 2 }]; return after(boxes[0]!, boxes); });
show("argument temporary", () => { const boxes = [1, 2, 3].map((n): Box => ({ n })); return after(boxes[1]!, boxes); });
export {};
