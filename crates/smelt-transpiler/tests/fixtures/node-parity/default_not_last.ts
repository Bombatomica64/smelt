// A `default` that is not the last case: the labels are tested first, then the
// bodies run in source order from the first one to run.
function f(n: number): string { let out = ""; switch (n) { case 1: out += "one "; default: out += "rest "; case 2: out += "two"; } return out; }
function empty(n: number): string { switch (n) { case 1: return "one"; default: case 2: case 3: return "rest"; case 4: return "four"; } }
function tail(n: number): string { let o = "t"; switch (n) { case 1: o += 1; break; default: o += "d"; break; case 5: case 6: } return o; }
function tailDefault(n: number): string { let o = "t"; switch (n) { case 1: o += 1; break; case 5: default: } return o; }
function onlyFirst(n: number): string { let o = ""; switch (n) { default: case 9: o += "a"; case 1: case 2: o += "b"; break; case 3: o += "c"; case 4: } return o; }
const seen: string[] = [];
function label(n: number): number { seen.push("L" + n); return n; }
function order(v: any): string { seen.length = 0; let o = ""; switch (v) { case label(1): o += "a"; default: o += "d"; break; case label(2): case label(3): o += "b"; case label(1): o += "again"; } return o + " " + seen.join(); }
function loop(xs: string[]): string[] { const log: string[] = [];
  outer: for (const x of xs) { for (let i = 0; i < 3; i++) { switch (x) { case "skip": continue; default: log.push(x + i); if (i === 1) break; case "row": log.push("row" + i); continue outer; case "end": break outer; } log.push("after" + i); } }
  return log; }
function scope(n: number): string { const later: (() => string)[] = []; switch (n) { case 1: let held: string | undefined = "h"; later.push(() => held + "1"); default: held = (held! ?? "") as string + "d"; later.push(() => held!); case 2: later.push(() => "two"); } return later.map((g) => g()).join(); }
type Shape = { kind: "dot"; x: number } | { kind: "box"; w: number } | { kind: "line"; x: number; w: number };
function area(s: Shape): number { let t = 0; switch (s.kind) { case "box": t += s.w; break; default: t += 100; case "dot": t += (s as any).x; } return t; }
function area2(s: Shape): number { switch (s.kind) { default: case "box": return s.w; case "dot": return s.x; } }
function kinds(v: string | number | boolean): string { switch (typeof v) { default: case "string": return "sd" + String(v).length; case "number": return "n" + v.toFixed(1); } }
function mixed(v: any): string { switch (v) { case null: return "null"; default: return "other"; case undefined: case "a": return "ua"; } }
function thrown(n: number): string { try { switch (n) { default: throw new Error("d" + n); case 1: case 2: return "ok"; } } catch (e) { return (e as Error).message; } finally { seen.push("f"); } }
function returns(n: number): number { switch (n) { case 0: return 0; default: if (n > 5) return 5; case 3: return 3; } }
console.log([1, 2, 3].map(f), [1, 2, 3, 4, 5].map(empty), [1, 2, 5, 6].map(tail), [1, 5, 6].map(tailDefault), [1, 2, 3, 4, 9, 10].map(onlyFirst));
console.log([1, 2, 3, 4].map(order)); console.log(loop(["skip", "a", "row", "b", "end", "z"])); 
try { console.log(scope(1)); } catch (e) { console.log((e as Error).name); } console.log(scope(2)); try { console.log(scope(3)); } catch (e) { console.log((e as Error).name); }
console.log(area({ kind: "dot", x: 1 }), area({ kind: "box", w: 2 }), area({ kind: "line", x: 3, w: 4 }), area2({ kind: "dot", x: 1 }), area2({ kind: "box", w: 2 }), area2({ kind: "line", x: 3, w: 4 }));
console.log(["ab", 2, true].map(kinds), [null, undefined, "a", 5].map(mixed), [1, 2, 3].map(thrown), [0, 3, 4, 9].map(returns));
