// A parameter that is assigned another container keeps the caller's as it was then.
function replaced(a: number[], b: number[]): string { a = [9]; a.push(1); b.push(2); return a.join() + "|" + b.join(); }
const xs = [0];
console.log(replaced(xs, xs), xs.join());
function before(a: number[]): number { a.push(5); a = [9]; a.push(1); return a.length; }
const ys = [0]; console.log(before(ys), ys.join());
function dict(d: Record<string, number>): number { d["x"] = 1; d = { y: 2 }; d["z"] = 3; return Object.keys(d).length; }
const r: Record<string, number> = {}; console.log(dict(r), Object.keys(r).join());
function members(s: Set<number>): number { s.add(1); s = new Set([4, 5]); s.add(6); return s.size; }
const kept = new Set<number>(); console.log(members(kept), kept.size);
function sometimes(a: number[], reset: boolean): string { if (reset) { a = []; } a.push(7); return a.join(); }
const zs = [1]; console.log(sometimes(zs, true), zs.join(), sometimes(zs, false), zs.join());
function handedOn(a: number[]): number { a = a.concat([8]); return before(a) + a.length; }
const hs = [1]; console.log(handedOn(hs), hs.join());
function grown(a: number[]): number[] { while (a.length < 4) { a = [...a, a.length]; a.push(0); } return a; }
const gs = [5]; console.log(grown(gs).join(), gs.join());
interface Cell { v: number }
function cell(o: Cell): number { o.v = 1; o = { v: 5 }; o.v += 1; return o.v; }
const c: Cell = { v: 0 }; console.log(cell(c), c.v);
function captured(a: number[]): number { const add = (): void => { a.push(3); }; add(); a = [1]; add(); return a.length; }
const cs: number[] = []; console.log(captured(cs), cs.join());
class Store { fill(a: number[]): string { a.push(1); a = [2]; a.push(3); return a.join(); } }
const ss: number[] = []; console.log(new Store().fill(ss), ss.join());
const local = (a: number[]): string => { a.push(1); a = [2]; a.push(3); return a.join(); };
const ls: number[] = []; console.log(local(ls), ls.join());
function fresh(): number[] { return [8]; }
function called(a: number[]): string { a.push(1); a = fresh(); a.push(2); return a.join(); }
const fs: number[] = []; console.log(called(fs), fs.join());
function nested(rows: number[][]): string { rows[0]!.push(1); rows = [[2]]; rows[0]!.push(3); return rows.join("|"); }
const ns = [[0]]; console.log(nested(ns), ns.join("|"));
function swapped(a: number[], b: number[]): string { const t = a; a = b; b = t; a.push(1); b.push(2); return a.join() + "|" + b.join(); }
const p1 = [10]; const p2 = [20]; console.log(swapped(p1, p2), p1.join(), p2.join());
// The assignment can sit in a closure, at any depth, whether or not it runs.
function inClosure(a: number[]): string { a.push(1); const reset = (): number => { a = [7, 8]; return 0; }; reset(); a.push(2); return a.join(); }
const cl: number[] = []; console.log(inClosure(cl), cl.join());
function deeper(a: number[]): string { a.push(1); const outer = (): void => { const inner = (): void => { a = [7]; }; inner(); a.push(5); }; outer(); a.push(2); return a.join(); }
const ds: number[] = []; console.log(deeper(ds), ds.join());
function neverRun(a: number[]): number { a.push(1); const reset = (): number => { a = []; return 0; }; return a.length; }
const nr = [4]; console.log(neverRun(nr), nr.join());
function setInClosure(s: Set<number>): number { s.add(1); const reset = (): void => { s = new Set([4, 5]); }; reset(); s.add(6); return s.size; }
const sc = new Set<number>(); console.log(setInClosure(sc), sc.size);
function dictInClosure(d: Record<string, number>): number { d["x"] = 1; const reset = (): void => { d = { y: 2 }; }; reset(); d["z"] = 3; return Object.keys(d).length; }
const dc: Record<string, number> = {}; console.log(dictInClosure(dc), Object.keys(dc).join());
const arrow = (a: number[]): string => { a.push(1); const reset = (): void => { a = [2]; }; reset(); a.push(3); return a.join(); };
const as: number[] = []; console.log(arrow(as), as.join());
