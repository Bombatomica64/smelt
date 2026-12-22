interface Opt { a: number; b?: string; c: number | null }
function one(o: Opt, k: keyof Opt): number | string | null | undefined { return o[k]; }
function two(o: Opt | undefined, k: keyof Opt): number | string | null | undefined { return o?.[k]; }
const full: Opt = { a: 1, c: null };
console.log(one(full, "a"), one(full, "b"), one(full, "c"), two(full, "a"), two(full, "b"), two(full, "c"), two(undefined, "a"));
interface Flags { x?: number; y?: number }
const sum = (f: Flags, k: keyof Flags) => (f[k] ?? 10) + 1;
console.log(sum({ x: 2 }, "x"), sum({ x: 2 }, "y"));
class Pt { constructor(public x?: number, public y?: number) {} len(): number { return (this.x ?? 0) + (this.y ?? 0); } }
function coord(p: Pt, k: "x" | "y"): number | undefined { return p[k]; }
console.log(coord(new Pt(3), "x"), coord(new Pt(3), "y"));
function part(p: Partial<Pt>, k: "x" | "y"): number | undefined { return p[k]; }
console.log(part(new Pt(4), "x"));
interface Maybe { a: number; b?: string; c: number | null }
function pickMaybe(o: Maybe | undefined | null, k: keyof Maybe): number | string | null | undefined { return o?.[k]; }
const filled: Maybe = { a: 1, c: null };
console.log(pickMaybe(filled, "a"), pickMaybe(filled, "b"), pickMaybe(filled, "c"), pickMaybe(undefined, "a"), pickMaybe(null, "c"));
