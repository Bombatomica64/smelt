type Json = string | number | boolean | null | Json[] | { [k: string]: Json };
type Loose = string | number | boolean | null | undefined | Loose[] | { [k: string]: Loose };
const keys = (v: Loose): string[] => (v === null || v === undefined || typeof v !== "object" ? [] : Array.isArray(v) ? v.flatMap(keys) : Object.keys(v).concat(Object.values(v).flatMap(keys)));
const j: Json = { a: [1, { b: null }], c: "x" };
console.log(keys(j), keys(undefined));
const l: Loose = j;
console.log(JSON.stringify(l), l);
const ls: Loose[] = [j, undefined, { z: undefined }];
console.log(ls, JSON.stringify(ls));
const m = new Map<string, Loose>([["j", j]]);
console.log(m);
const id = <T>(x: T): T => x;
console.log(id(j), id<Loose>(j));
const merged: Loose = { ...j, extra: undefined, more: [j] };
console.log(Object.keys(merged), JSON.stringify(merged));
function f(x: Loose = j): string { return JSON.stringify(x) ?? "none"; }
console.log(f(), f(null), f(j));
