// What may change which properties an object owns, or how it came to be.
type T1 = { a: number; b: number };
const t1: T1 = { a: 1, b: 2 }; delete (t1 as any).a; console.log(Object.keys(t1), Object.values(t1));
type T2 = { a: number; c: number };
const t2: T2 = { a: 1, c: 2 }; Object.defineProperty(t2, "a", { enumerable: false }); console.log(Object.keys(t2), Object.values(t2), Object.getOwnPropertyNames(t2));
type T3 = { a: number; d: number };
const t3: T3 = { a: 1, d: 2 }; Object.assign(t3, { z: 9 }); console.log(Object.keys(t3), Object.values(t3));
type T4 = { a: number; e: number };
const wide4 = { a: 1, e: 2, f: 3 }; const t4: T4 = { ...wide4 }; console.log(Object.keys(t4), Object.values(t4));
type T5 = { a: number; g: number };
const t5: T5 = Object.freeze({ a: 1, g: 2 }); console.log(Object.keys(t5), Object.values(t5));
type T6 = { a: number; h: number };
function f6(t?: T6) { return Object.keys(t!); }
try { console.log(f6({ a: 1, h: 2 })); f6(); } catch (e) { console.log((e as Error).name); }
type T7 = { a: number; i: number };
const t7 = Object.fromEntries([["a", 1], ["i", 2], ["j", 3]]) as T7; console.log(Object.keys(t7), Object.values(t7));
type T8 = { a: number; k: number };
const list8: T8[] = [{ a: 1, k: 2 }, { a: 3, k: 4 }]; console.log(list8.map((t) => Object.values(t)), list8.flatMap(Object.values));
type T9 = { a: number; l: number };
const t9 = structuredClone({ a: 1, l: 2, m: 3 }) as T9; console.log(Object.keys(t9));
type Ta = { a: number; n: number };
const ta = {} as Ta; console.log(Object.keys(ta), Object.values(ta)); ta.n = 1; ta.a = 2; console.log(Object.keys(ta).sort(), Object.values(ta).length);
type Tb = { a: number; o: number };
const tb: Partial<Tb> = {}; tb.o = 4; console.log(Object.keys(tb), Object.values(tb));
type Tc = { a: number } | { p: string };
const tc: Tc = { p: "x" }; function fc(t: Tc) { return Object.keys(t); } console.log(fc(tc), fc({ a: 1 }));
type Td = { a: number } & { q: number };
const td: Td = { q: 1, a: 2 }; console.log(Object.keys(td).length, Object.values(td).reduce((x, y) => x + y, 0));
