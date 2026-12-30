// Patterns over untyped values: missing items, defaults, a rest and a swap; and
// `++` and `+=` on an untyped value that may be absent by its type.
const o: any = { n: 1, s: "a", list: [5, undefined, null] };
let n = (o as { n?: unknown } | undefined)?.n as any; n++; console.log(n);
const box: { v?: any } = {}; let a = box?.v; a++; console.log(a);
let b = (box as { v?: any } | undefined)?.v; b = "x"; b += 1; console.log(b);
const [p = "d", q = "e", r = "f", s = "g"] = o.list; console.log(p, q, r, s);
const [[deep] = [7], ...rest]: any = [undefined, 8, 9]; console.log(deep, rest.length);
function take([x, y = 2]: any): string { return `${x} ${y} ${typeof x}`; }
console.log(take([]), take([1]), take([1, 3]), take("hi"));
const untyped: unknown[] = [1]; const [u, w] = untyped; console.log(u, w, w === undefined, u !== undefined);
let t1: any, t2: any; [t1, t2] = [1] as any; console.log(t1, t2); [t1, t2] = [t2, t1]; console.log(t1, t2);
const pick = ([k, v]: any) => k in v; console.log(pick(["a", { a: 1 }]));
const [f] = [(x: number) => x + 1] as any; console.log(f(1));
const [m] = [{ z: { y: 1 } }] as any; console.log(m.z.y, m?.q?.y); m.z.y++; console.log(m.z.y);
for (const [k, v = "none"] of Object.entries({ a: 1, b: undefined } as any)) console.log(k, v);
