interface Rec { column: number; }
const cursor: Rec = { column: 4 };
function g1(w: string[] | undefined) { return w ?? [1]; }
function g2(w: string[] | undefined, up: boolean) { return w ?? (up ? [1] : ["x"]); }
function g3(w: string[] | undefined, up: boolean) { return w ?? (up ? [1] : "none"); }
function g4(w: Rec[] | undefined) { return w ?? [{ column: 2 }]; }
function g5(w: string | undefined, up: boolean) { return w ?? (up ? [1] : 2); }
function g6(w: Rec | undefined, up: boolean) { return w ?? (up ? { column: 3 } : 2); }
function g7(w: Rec | undefined, up: boolean) { return w ?? (up ? { column: 3, extra: 1 } : cursor); }
function g8(w: string | undefined, up: boolean) { return w || (up ? 1 : false); }
const show = (v: unknown): string => JSON.stringify(v) ?? "undefined";
console.log(show(g1(undefined)), show(g2(undefined, true)), show(g3(undefined, true)), show(g3(undefined, false)), show(g4(undefined)));
console.log(show(g5(undefined, true)), show(g5(undefined, false)), show(g6(undefined, true)), show(g6(undefined, false)), show(g7(undefined, true)), show(g8("", true)), show(g8("", false)));
