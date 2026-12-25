// A getter an untyped record holds runs only where a fallback or a default reads it.
let runs = 0;
const d: Record<string, unknown> = { get x() { runs++; return 7; }, y: 1 };
const cast = (v: number | undefined, r: Record<string, unknown>): number => v ?? (r.x as number);
const text = (v: string | undefined, r: Record<string, unknown>): string => v ?? (r.x as string);
const plain = (v: unknown, r: Record<string, unknown>): unknown => v ?? r.x;
const wide = (v: number | undefined, r: Record<string, unknown>): unknown => v ?? r.x;
const any1 = (v: number | undefined, r: any): number => v ?? r.x;
const key = (v: number | undefined, r: Record<string, unknown>, k: string): unknown => v ?? r[k];
const maybe = (v: number | undefined, r: Record<string, unknown> | undefined): unknown => v ?? r?.x;
const dflt = (r: Record<string, unknown>, v: number = r.x as number): number => v;
const cond = (v: boolean, r: Record<string, unknown>): boolean => v || r.x === 7;
const sum = (v: number | undefined, r: Record<string, unknown>): unknown => v ?? [r.x, 1];
const obj = (v: unknown, r: Record<string, unknown>): unknown => v ?? { a: r.x };
const s = (label: string, value: unknown): void => { console.log(label, value, runs); runs = 0; };
s("cast", cast(1, d)); s("text", text("t", d)); s("plain", plain(1, d)); s("wide", wide(1, d)); s("any", any1(1, d)); s("key", key(1, d, "x"));
s("maybe", maybe(1, d)); s("dflt", dflt(d, 1)); s("cond", cond(true, d)); s("sum", sum(1, d)); s("obj", obj(1, d));
s("cast", cast(undefined, d)); s("wide", wide(undefined, d)); s("key", key(undefined, d, "x")); s("maybe", maybe(undefined, d)); s("dflt", dflt(d)); s("sum", sum(undefined, d)); s("obj", obj(undefined, d));
export {};
