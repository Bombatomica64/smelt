// `null` and `undefined` reaching a parameter typed as an object: the body runs
// up to the first use, which throws what Node throws there.
import { make } from "./caller.ts";
import type { Part } from "./types.ts";

type Counts = Record<string, number>;

const none: any = JSON.parse("null");
let missing: any;

function attempt(run: () => unknown): string {
  try {
    return String(run());
  } catch (e) {
    return String(e);
  }
}

/** Only the class of the error, where Node's text names a source expression. */
function kind(run: () => unknown): string {
  try {
    return String(run());
  } catch (e) {
    return e instanceof TypeError ? "TypeError" : "other " + String(e);
  }
}

function show(label: string, ...results: string[]): void {
  console.log(label + ": " + results.join(" | "));
}

// Reads, writes and repeated uses.
function name(p: Part): string { return p.name; }
function twice(p: Part): string { return p.name + p.name + String(p.size); }
function store(p: Part): string { p.name = "w"; return p.name; }
const arrow = (p: Part): string => p.name;
for (const v of [none, missing, { name: "n" }] as any[]) {
  show("member", attempt(() => name(v)), attempt(() => twice(v)), attempt(() => arrow(v)), attempt(() => store(v)));
}
show("asserted", attempt(() => name(none as Part)), attempt(() => name(missing as Part)), name({ name: "z" } as Part));

function onlyChecked(p: Part): string { return p.name; }
show("checked", onlyChecked({ name: "t" }));

// Only one of the two absent values arrives.
function onlyNull(p: Part): string { return p.name; }
function onlyUndefined(p: Part): string { return p.name; }
show("one kind", attempt(() => onlyNull(null as any)), onlyNull({ name: "1" }), attempt(() => onlyUndefined(undefined as any)), onlyUndefined({ name: "2" }));

// Reached only through other functions.
function inner(p: Part): string { return "in " + p.name; }
function outer(p: Part): string { return inner(p); }
function chain(p: Part): string { return outer(p); }
show("chain", attempt(() => chain(none)), attempt(() => chain(missing)), chain({ name: "c" }));

// The body may ask, and runs until the use.
const seen: string[] = [];
function logs(p: Part): string { seen.push("ran"); return p.name; }
function asks(p: Part): string {
  return `${typeof p} ${p === null} ${p === undefined} ${p == null} ${!p} ${String(p)} ${p?.name}`;
}
show("asks", attempt(() => logs(none)), String(seen.length), asks(none), asks(missing), asks({ name: "a" }).slice(0, 35));
function guarded(p: Part): string { if (p) return p.name; return "absent"; }
function early(p: Part): string { if (p === null || p === undefined) return "gone " + String(p); return p.name; }
function orElse(p: Part): string { return (p ?? { name: "nn" }).name + (p || { name: "oo" }).name; }
show("guards", guarded(none), guarded(missing), guarded({ name: "g" }), early(none), early(missing), early({ name: "e" }), orElse(none), orElse({ name: "p" }));

// A default answers `undefined`, never `null`.
function withDefault(p: Part = { name: "d" }): string { return p.name; }
function asked(p?: Part): string { return `${p === null} ${p === undefined}`; }
show("default", attempt(() => withDefault(none)), withDefault(missing), withDefault(), withDefault({ name: "g" }), asked(none), asked(missing), asked());

// Destructured parameters.
function des({ name }: Part): string { return name; }
function desDefault({ name = "dn" }: Part = { name: "whole" }): string { return name; }
show("pattern", kind(() => des(none)), kind(() => des(missing)), des({ name: "p" }), kind(() => desDefault(none)), desDefault(missing), desDefault());

// Constructors, methods, statics, overrides and overloads.
export class Box {
  held: string;
  constructor(p: Part) { this.held = p.name; }
  take(p: Part): string { return this.held + p.name; }
  static make(p: Part): Box { return new Box(p); }
}
class Property { readonly p: Part; constructor(p: Part) { this.p = p; } get n(): string { return this.p.name; } }
class Base { read(p: Part): string { return "base " + p.name; } }
class Derived extends Base { read(p: Part): string { return "derived " + String(p === null); } }
abstract class Shape { abstract take(p: Part): string; run(v: any): string { return this.take(v); } }
class Square extends Shape { take(p: Part): string { return "sq " + p.name; } }
function over(p: Part): string;
function over(p: Part, extra: number): string;
function over(p: Part, extra?: number): string { return p.name + String(extra); }
const base: Base = new Derived();
show("classes", attempt(() => new Box(none).held), attempt(() => new Box({ name: "b" }).take(none)), attempt(() => Box.make(missing).held), kind(() => new Property(none).n), new Property({ name: "f" }).n);
show("overrides", attempt(() => base.read(none)), attempt(() => new Base().read(none)), attempt(() => new Square().run(none)), new Square().run({ name: "s" }));
show("overloads", attempt(() => over(none)), attempt(() => over(none, 1)), over({ name: "o" }, 2));
show("modules", attempt(() => make(none)), attempt(() => make({ name: "m" })));

// Operations on a record.
function count(p: Counts): number { return Object.keys(p).length; }
function has(p: Counts): boolean { return "a" in p; }
function forIn(p: Counts): string { let s = "-"; for (const k in p) s += k; return s; }
function del(p: Counts): number { delete p.a; return Object.keys(p).length; }
function assigned(p: Part): string { return JSON.stringify(Object.assign({}, p)); }
function spread(p: Part): string { return JSON.stringify({ ...p, z: 1 }); }
function instance(p: Part): boolean { return p instanceof Date; }
function same(p: Part, q: Part): boolean { return p === q; }
for (const v of [none, missing, { a: 2 }] as any[]) {
  show("record", kind(() => count(v)), kind(() => has(v)), forIn(v), kind(() => del(v)));
}
for (const v of [none, missing, { name: "r" }] as any[]) {
  show("whole", assigned(v), spread(v), String(instance(v)), String(same(v, v)), String(same(v, none)));
}

// Stored first, used later.
function inList(p: Part): string { const xs: Part[] = [p]; return xs[0].name; }
function pushed(p: Part): string { const xs: Part[] = []; xs.push(p); return xs[0].name; }
function inMap(p: Part): string { const m = new Map<string, Part>(); m.set("k", p); return m.get("k")!.name; }
function returned(p: Part): Part { return p; }
function captured(p: Part): () => string { return () => p.name; }
function identity<T>(value: T): T { return value; }
function generic(p: Part): string { return identity(p).name; }
function reduced(p: Part): string { return [1, 2].reduce((held: Part, _n: number) => held, p).name; }
function mapped(p: Part): string { return [1].map((): Part => p)[0].name; }
function assignedAgain(p: Part): string { p = { name: "again" }; return p.name; }
for (const v of [none, missing, { name: "ok" }] as any[]) {
  show("stored", kind(() => inList(v)), kind(() => pushed(v)), kind(() => inMap(v)), kind(() => returned(v).name), kind(captured(v)), kind(() => generic(v)), kind(() => reduced(v)), kind(() => mapped(v)), assignedAgain(v));
}

// A use behind a `catch` that an earlier use reaches still throws.
function twiceCaught(p: Part): string {
  let s = "";
  try { s += p.name; } catch (e) { s += "caught "; } finally { s += "fin "; }
  try { s += p.name; } catch { s += "again"; }
  return s;
}
function looped(p: Part): string {
  let s = "";
  for (let i = 0; i < 2; i++) {
    try { s += p.name; } catch { s += "x"; continue; }
    s += p.name;
  }
  return s;
}
for (const v of [none, missing, { name: "k" }] as any[]) show("caught", twiceCaught(v), looped(v));
