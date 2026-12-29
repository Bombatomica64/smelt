// A value held once whose conversion is written part by part.
interface Rec { n: number; s: string }
type Pair = [Rec, string];
function makePair(): Pair { console.log("make Pair"); return [{ n: 1, s: "a" }, "p"]; }
function maybePair(on: boolean): Pair | undefined { return on ? makePair() : undefined; }
function asAnyPair(x: Pair): any { return x; }
type Nest = [[Rec, string], Rec];
function makeNest(): Nest { console.log("make Nest"); return [[{ n: 2, s: "b" }, "q"], { n: 3, s: "c" }]; }
function maybeNest(on: boolean): Nest | undefined { return on ? makeNest() : undefined; }
function asAnyNest(x: Nest): any { return x; }
type OptPart = [Rec | undefined, string[]];
function makeOptPart(): OptPart { console.log("make OptPart"); return [{ n: 4, s: "d" }, ["r"]]; }
function maybeOptPart(on: boolean): OptPart | undefined { return on ? makeOptPart() : undefined; }
function asAnyOptPart(x: OptPart): any { return x; }
type Uni = string | [Rec, string];
function makeUni(): Uni { console.log("make Uni"); return [{ n: 5, s: "e" }, "t"]; }
function maybeUni(on: boolean): Uni | undefined { return on ? makeUni() : undefined; }
function asAnyUni(x: Uni): any { return x; }
type Lists = { a: Rec[]; b: [string, Rec] };
function makeLists(): Lists { console.log("make Lists"); return { a: [{ n: 6, s: "f" }], b: ["u", { n: 7, s: "g" }] }; }
function maybeLists(on: boolean): Lists | undefined { return on ? makeLists() : undefined; }
function asAnyLists(x: Lists): any { return x; }
type Fn = [(x: Rec) => Rec, string];
function makeFn(): Fn { console.log("make Fn"); return [(x: Rec) => ({ n: x.n + 1, s: x.s }), "f"]; }
function maybeFn(on: boolean): Fn | undefined { return on ? makeFn() : undefined; }
function asAnyFn(x: Fn): any { return x; }
function show(x: any): string { return JSON.stringify(x) ?? "none"; }
function made<T>(x: T): T { console.log("made"); return x; }
async function run(): Promise<void> {
  {
    const direct: any = makePair(); console.log(show(direct));
    const some: any = maybePair(true); const none: any = maybePair(false); console.log(show(some), show(none));
    const xs: any[] = [makePair(), makePair()].map((x) => asAnyPair(x)); console.log(show(xs));
    const d: Record<string, Pair> = { k: makePair() }; const da: any = d; console.log(show(da));
    const m = new Map<string, Pair>([["k", makePair()]]); for (const [key, x] of m) console.log(key, asAnyPair(x));
    const later: any = await Promise.resolve(makePair()); console.log(show(later));
    const f: (x: Pair) => any = asAnyPair; const g: (x: any) => any = f as any; console.log(show(g(makePair())));
    const h: any = () => makePair(); console.log(show(h()));
    const given: any = (x: Pair) => show(x); console.log(given(makePair()));
    const u: Pair | number = made(makePair()); const ua: any = u; console.log(show(ua));
    const wide: unknown[] = [makePair()]; console.log(show(wide));
  }
  {
    const direct: any = makeNest(); console.log(show(direct));
    const some: any = maybeNest(true); const none: any = maybeNest(false); console.log(show(some), show(none));
    const xs: any[] = [makeNest(), makeNest()].map((x) => asAnyNest(x)); console.log(show(xs));
    const d: Record<string, Nest> = { k: makeNest() }; const da: any = d; console.log(show(da));
    const m = new Map<string, Nest>([["k", makeNest()]]); for (const [key, x] of m) console.log(key, asAnyNest(x));
    const later: any = await Promise.resolve(makeNest()); console.log(show(later));
    const f: (x: Nest) => any = asAnyNest; const g: (x: any) => any = f as any; console.log(show(g(makeNest())));
    const h: any = () => makeNest(); console.log(show(h()));
    const given: any = (x: Nest) => show(x); console.log(given(makeNest()));
    const u: Nest | number = made(makeNest()); const ua: any = u; console.log(show(ua));
    const wide: unknown[] = [makeNest()]; console.log(show(wide));
  }
  {
    const direct: any = makeOptPart(); console.log(show(direct));
    const some: any = maybeOptPart(true); const none: any = maybeOptPart(false); console.log(show(some), show(none));
    const xs: any[] = [makeOptPart(), makeOptPart()].map((x) => asAnyOptPart(x)); console.log(show(xs));
    const d: Record<string, OptPart> = { k: makeOptPart() }; const da: any = d; console.log(show(da));
    const m = new Map<string, OptPart>([["k", makeOptPart()]]); for (const [key, x] of m) console.log(key, asAnyOptPart(x));
    const later: any = await Promise.resolve(makeOptPart()); console.log(show(later));
    const f: (x: OptPart) => any = asAnyOptPart; const g: (x: any) => any = f as any; console.log(show(g(makeOptPart())));
    const h: any = () => makeOptPart(); console.log(show(h()));
    const given: any = (x: OptPart) => show(x); console.log(given(makeOptPart()));
    const u: OptPart | number = made(makeOptPart()); const ua: any = u; console.log(show(ua));
    const wide: unknown[] = [makeOptPart()]; console.log(show(wide));
  }
  {
    const direct: any = makeUni(); console.log(show(direct));
    const some: any = maybeUni(true); const none: any = maybeUni(false); console.log(show(some), show(none));
    const xs: any[] = [makeUni(), makeUni()].map((x) => asAnyUni(x)); console.log(show(xs));
    const d: Record<string, Uni> = { k: makeUni() }; const da: any = d; console.log(show(da));
    const m = new Map<string, Uni>([["k", makeUni()]]); for (const [key, x] of m) console.log(key, asAnyUni(x));
    const later: any = await Promise.resolve(makeUni()); console.log(show(later));
    const f: (x: Uni) => any = asAnyUni; const g: (x: any) => any = f as any; console.log(show(g(makeUni())));
    const h: any = () => makeUni(); console.log(show(h()));
    const given: any = (x: Uni) => show(x); console.log(given(makeUni()));
    const u: Uni | number = made(makeUni()); const ua: any = u; console.log(show(ua));
    const wide: unknown[] = [makeUni()]; console.log(show(wide));
  }
  {
    const direct: any = makeLists(); console.log(show(direct));
    const some: any = maybeLists(true); const none: any = maybeLists(false); console.log(show(some), show(none));
    const xs: any[] = [makeLists(), makeLists()].map((x) => asAnyLists(x)); console.log(show(xs));
    const d: Record<string, Lists> = { k: makeLists() }; const da: any = d; console.log(show(da));
    const m = new Map<string, Lists>([["k", makeLists()]]); for (const [key, x] of m) console.log(key, asAnyLists(x));
    const later: any = await Promise.resolve(makeLists()); console.log(show(later));
    const f: (x: Lists) => any = asAnyLists; const g: (x: any) => any = f as any; console.log(show(g(makeLists())));
    const h: any = () => makeLists(); console.log(show(h()));
    const given: any = (x: Lists) => show(x); console.log(given(makeLists()));
    const u: Lists | number = made(makeLists()); const ua: any = u; console.log(show(ua));
    const wide: unknown[] = [makeLists()]; console.log(show(wide));
  }
  {
    const direct: any = makeFn(); console.log(show(direct));
    const some: any = maybeFn(true); const none: any = maybeFn(false); console.log(show(some), show(none));
    const xs: any[] = [makeFn(), makeFn()].map((x) => asAnyFn(x)); console.log(show(xs));
    const d: Record<string, Fn> = { k: makeFn() }; const da: any = d; console.log(show(da));
    const later: any = await Promise.resolve(makeFn()); console.log(show(later));
    const f: (x: Fn) => any = asAnyFn; const g: (x: any) => any = f as any; console.log(show(g(makeFn())));
    const h: any = () => makeFn(); console.log(show(h()));
    const given: any = (x: Fn) => show(x); console.log(given(makeFn()));
    const u: Fn | number = made(makeFn()); const ua: any = u; console.log(show(ua));
    const wide: unknown[] = [makeFn()]; console.log(show(wide));
  }
}
await run();
