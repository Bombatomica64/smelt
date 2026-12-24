type Nested = number | Nested[];
type Json = string | number | null | Json[] | { [k: string]: Json };
function nest(): number { const a: any = [1]; a.push(a); const n = a as Nested; let c: Nested = n; let s = 0; for (let i = 0; i < 4; i++) { if (typeof c === "number") return -1; s += c[0] as number; c = c[1]; } return s; }
function js(): string { const a: any = { x: 1 }; a.me = a; let c = a as Json; for (let i = 0; i < 3; i++) { if (c === null || typeof c !== "object" || Array.isArray(c)) return "no"; c = c["me"]; } return typeof c; }
console.log(nest()); console.log(js());
