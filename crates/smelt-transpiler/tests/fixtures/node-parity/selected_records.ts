// `??`, `||`, `&&` and `?:` over two declared types answer one of the two
// objects, the same one, with its own members: nothing is added, dropped or
// converted to make it fit the other type.
interface Tagged { kind: string }
interface Named { name: string; n: number }
interface Kinded { kind: string; n: number }
interface Count { n: number }
interface More { n: number; extra: string }
interface Text { n: string }
interface Loose { n: number; note?: string }
class Kind { kind = "k"; n = 1; hi(): string { return this.kind; } }
class Mark { n = 2; }
class Base { k = "base"; hi(): string { return "hi " + this.k; } }
class Sub extends Base { extra = 1; hi(): string { return "sub " + this.extra; } }

const show = (v: unknown): string => v === undefined ? "undefined" : v === null ? "null" : JSON.stringify(v);

// No member in common.
function apart(x: Tagged | undefined, y: Named | undefined): string { const r = x ?? y; return r === undefined ? "undefined" : JSON.stringify(r) + ("name" in r); }
function apartPresent(x: Tagged | undefined, y: Named): string { const r = x ?? y; return JSON.stringify(r) + ("name" in r); }
function apartOr(x: Tagged | undefined, y: Named | undefined): string { const r = x || y; return r === undefined ? "undefined" : JSON.stringify(r) + ("name" in r); }
function apartOrPresent(x: Tagged | undefined, y: Named): string { const r = x || y; return JSON.stringify(r) + ("name" in r); }
function apartIf(up: boolean, x: Tagged | undefined, y: Named | undefined): string { const r = up ? x : y; return r === undefined ? "undefined" : JSON.stringify(r) + ("name" in r); }
const tagged: Tagged = { kind: "a" };
const named: Named = { name: "b", n: 1 };
console.log("apart ??", apart(tagged, undefined), apart(undefined, named), apart(undefined, undefined), apartPresent(undefined, named), apartPresent(tagged, named));
console.log("apart ||", apartOr(tagged, undefined), apartOr(undefined, named), apartOr(undefined, undefined), apartOrPresent(undefined, named), apartOrPresent(tagged, named));
console.log("apart ?:", apartIf(true, tagged, named), apartIf(false, tagged, named), apartIf(true, undefined, named), apartIf(false, tagged, undefined));
function apartSame(x: Tagged | undefined, y: Named | undefined): string { return `${(x ?? y) === y} ${(x || y) === y} ${(x ? x : y) === y}`; }
console.log("apart same", apartSame(undefined, named), apartSame(tagged, named));

// Members in common.
function fewer(x: Kinded | undefined, y: Count | undefined) { return x ?? y; }
function more(x: Count | undefined, y: More | undefined) { return x ?? y; }
function other(x: Count | undefined, y: Text | undefined) { return x ?? y; }
function both(x: Kinded | undefined, y: Count | null | undefined) { return x ?? y; }
function inst(x: Kind | undefined, y: Mark | undefined) { return x ?? y; }
function wider(x: Mark | undefined, y: Kind) { return x ?? y; }
function chain(x: Kinded | undefined, y: Count | undefined) { return x ?? y ?? { n: 9 }; }
const m: More = { n: 3, extra: "e" };
console.log("??", show(fewer(undefined, { n: 1 })), show(more(undefined, m)), show(other(undefined, { n: "s" })));
console.log("??", show(both(undefined, { n: 1 })), show(both(undefined, null)), show(inst(undefined, new Mark())), show(chain(undefined, { n: 4 })), show(chain(undefined, undefined)));
console.log("??", show(fewer({ kind: "k", n: 5 }, { n: 1 })), show(inst(new Kind(), undefined)), show(wider(undefined, new Kind())));
function moreOrNull(x: Count | undefined, y: More | null | undefined) { return x ?? y; }
console.log("same ??", more(undefined, m) === m, moreOrNull(undefined, m) === m);
console.log("absent ??", show(more(undefined, undefined)), show(more({ n: 1 }, undefined)), show(moreOrNull(undefined, null)), show(moreOrNull(undefined, undefined)), show(moreOrNull({ n: 1 }, null)));

function fewerOr(x: Kinded | undefined, y: Count | undefined) { return x || y; }
function moreOr(x: Count | undefined, y: More | undefined) { return x || y; }
function otherOr(x: Count | undefined, y: Text) { return x || y; }
function instOr(x: Kind | undefined, y: Mark | null) { return x || y; }
function chainOr(x: Kinded | undefined, y: Count | undefined) { return x || y || { n: 9 }; }
console.log("||", show(fewerOr(undefined, { n: 1 })), show(moreOr(undefined, m)), show(otherOr(undefined, { n: "s" })), show(instOr(undefined, new Mark())), show(instOr(undefined, null)), show(chainOr(undefined, { n: 4 })), show(chainOr(undefined, undefined)));
console.log("same ||", moreOr(undefined, m) === m, show(moreOr(undefined, undefined)), show(moreOr({ n: 1 }, undefined)));

function fewerIf(up: boolean, x: Kinded, y: Count) { return up ? x : y; }
function moreIf(up: boolean, x: Count | undefined, y: More) { return up ? x : y; }
function otherIf(up: boolean, x: Count, y: Text | null) { return up ? x : y; }
function instIf(up: boolean, x: Kind, y: Mark) { return up ? x : y; }
function literalIf(up: boolean, x: Kinded) { return up ? x : { n: 9 }; }
console.log("?:", show(fewerIf(false, { kind: "k", n: 5 }, { n: 1 })), show(moreIf(false, undefined, m)), show(otherIf(false, { n: 1 }, { n: "s" })), show(otherIf(false, { n: 1 }, null)), show(instIf(false, new Kind(), new Mark())), show(literalIf(false, { kind: "k", n: 5 })), show(literalIf(true, { kind: "k", n: 5 })));
console.log("same ?:", moreIf(false, undefined, m) === m);

function fewerAnd(x: Kinded | undefined, y: Count) { return x && y; }
function moreAnd(x: Count | null, y: More | undefined) { return x && y; }
function guarded(on: boolean, x: Kinded, y: Count) { return (on && x) || y; }
console.log("&&", show(fewerAnd({ kind: "k", n: 5 }, { n: 1 })), show(fewerAnd(undefined, { n: 1 })), show(moreAnd({ n: 1 }, m)), show(moreAnd(null, m)), show(moreAnd({ n: 1 }, undefined)), show(guarded(true, { kind: "k", n: 5 }, { n: 1 })), show(guarded(false, { kind: "k", n: 5 }, { n: 1 })));
console.log("same &&", moreAnd({ n: 1 }, m) === m);

// A write through the result reaches the object it answers.
const count: Count = { n: 10 };
const kinded: Kinded = { kind: "w", n: 20 };
const byNullish = fewer(undefined, count);
if (byNullish) byNullish.n = 11;
console.log("write ??", count.n);
const byOr = fewerOr(undefined, count);
if (byOr) byOr.n = 12;
console.log("write ||", count.n);
fewerIf(false, kinded, count).n = 13;
fewerIf(true, kinded, count).n = 21;
console.log("write ?:", count.n, kinded.n);
const byAnd = fewerAnd(kinded, count);
if (byAnd) byAnd.n = 14;
console.log("write &&", count.n, kinded.n);
const byMore = more(undefined, m);
if (byMore) byMore.n = 30;
console.log("write view", m.n);

// A literal beside a declared type keeps every property it is written with.
function extra(x: Count | undefined) { return x ?? { n: 9, label: "x" }; }
function extraOr(x: Count | undefined) { return x || { n: 9, label: "x" }; }
function lacking(x: Kinded | undefined) { return x ?? { n: 9 }; }
function optional(x: Loose | undefined) { return x ?? { n: 9 }; }
console.log("literal", show(extra(undefined)), show(extraOr(undefined)), show(lacking(undefined)), show(lacking({ kind: "k", n: 5 })), show(optional(undefined)), show(optional({ n: 1, note: "t" })));

// A class holds the classes that extend it, not the reverse.
function up(x: Base | undefined, y: Sub): string { const r = x ?? y; return JSON.stringify(r) + r.hi() + (r === y) + (r instanceof Sub); }
function down(x: Sub | undefined, y: Base): string { const r = x ?? y; return JSON.stringify(r) + r.hi() + (r === y) + (r instanceof Sub); }
function upOr(x: Base | undefined, y: Sub): string { const r = x || y; return JSON.stringify(r) + r.hi() + (r === y) + (r instanceof Sub); }
console.log("class", up(undefined, new Sub()), up(new Base(), new Sub()), down(undefined, new Base()), down(new Sub(), new Base()), upOr(undefined, new Sub()), upOr(new Base(), new Sub()));

// A fallback with an absence the first operand does not have.
function gone(x: Count | undefined, y?: Count | null) { return x || y; }
function goneNull(x: Count | null, y?: More | null) { return x || y; }
function goneIf(x: Count | undefined, on: boolean, y?: More | null) { return x || (on ? count : y); }
function goneNullish(x: Count | null, y?: Count | null) { return x ?? y; }
console.log("absent ||", show(gone(undefined)), show(gone(undefined, null)), gone(undefined, count) === count, gone(count, null) === count);
console.log("absent ||", show(goneNull(null)), show(goneNull(null, null)), goneNull(null, m) === m, goneNull(count, m) === count);
console.log("absent ||", show(goneIf(undefined, false)), show(goneIf(undefined, false, null)), goneIf(undefined, false, m) === m, goneIf(undefined, true) === count, goneIf(m, true) === m);
console.log("absent ??", show(goneNullish(null)), show(goneNullish(null, null)), goneNullish(null, count) === count, goneNullish(count) === count);

// Records of which one cannot be shown at the other's type without a copy: the
// result is still the object itself, and a write through it reaches it.
interface Point { x: number; y?: number }
interface Label { x: number; name: string }
interface Mixed { x: number | string; m: string }
interface Mixeder { x: number | string | boolean }
class Box<T> { x = 1; constructor(public value: T) {} }
class Plain { x = 1; name = "plain"; }
interface Plains { x: number }
function pointOr(p: Point | null, n: Label): Point | Label { return p || n; }
function pointNullish(p: Point | null, n: Label): Point | Label { return p ?? n; }
function pointIf(p: Point, n: Label, k: boolean): Point | Label { return k ? p : n; }
function pointMaybe(p: Point | undefined, n: Label | null) { return p ?? n; }
const label: Label = { x: 7, name: "nn" };
const l1 = pointOr(null, label); l1.x += 1;
const l2 = pointNullish(null, label); l2.x += 1;
const l3 = pointIf({ x: 0 }, label, false); l3.x += 1;
const l4 = pointMaybe(undefined, label); if (l4) l4.x += 1;
console.log("missing optional", label.x, JSON.stringify([l1, l2, l3, l4]), l1 === label, l2 === label, l3 === label, l4 === label, "name" in l1, "y" in l2);
const point: Point = { x: 1 };
const l5 = pointOr(point, label); l5.x += 1;
const l6 = pointNullish(point, label); l6.x += 1;
console.log("missing optional", point.x, label.x, JSON.stringify([l5, l6]), l5 === point, l6 === point, show(pointMaybe(undefined, null)));

function wideOr(p: Mixeder | undefined, n: Mixed) { return p || n; }
function wideNullish(p: Mixeder | undefined, n: Mixed) { return p ?? n; }
const mixed: Mixed = { x: 1, m: "m" };
const w1 = wideOr(undefined, mixed); w1.x = "s";
console.log("other representation", mixed.x, JSON.stringify(w1), w1 === mixed);
const w2 = wideNullish(undefined, mixed); w2.x = 5;
console.log("other representation", mixed.x, JSON.stringify(w2), w2 === mixed);

function boxOr(p: Plains | undefined, n: Box<string>) { return p || n; }
function boxNullish(p: Plains | undefined, n: Box<string>) { return p ?? n; }
const box = new Box("v");
const b1 = boxOr(undefined, box); b1.x += 1;
const b2 = boxNullish(undefined, box); b2.x += 1;
console.log("generic class", box.x, JSON.stringify([b1, b2]), b1 === box, b2 === box);

function plainOr(p: Plains | undefined, n: Plain) { return p || n; }
function plainNullish(p: Plains | undefined, n: Plain) { return p ?? n; }
const plain = new Plain();
const p1 = plainOr(undefined, plain); p1.x += 1;
const p2 = plainNullish(undefined, plain); p2.x += 1;
console.log("class", plain.x, JSON.stringify([p1, p2]), p1 === plain, p2 === plain);

// A slot of one declared type takes every operand TypeScript assigns to it, as it
// takes that operand alone: straight, through a name, and from a union-typed
// parameter.
interface Titled { title: string }
interface Sized { title: string; size?: number }
interface Counted { title: string; size: number }
interface Loosely { title: string; size: number | string }
interface Greets { title: string; hi(): string }
class Page { size = 4; constructor(public title: string) {} hi(): string { return "hi " + this.title; } }
const text = (s: Sized): string => `${s.title}:${s.size ?? "-"}`;
const titled: Titled = { title: "t" };
const sized: Sized = { title: "s", size: 1 };
function direct(a: Sized | undefined, b: Titled): Sized { return a ?? b; }
function directOr(a: Sized | undefined, b: Titled): Sized { return a || b; }
function directIf(on: boolean, a: Sized, b: Titled): Sized { return on ? a : b; }
function directAnd(on: Sized | null, b: Titled): Sized | null { return on && b; }
function directArrow(b: Titled): (a?: Sized) => Sized { return (a) => a ?? b; }
console.log("slot return", text(direct(undefined, titled)), text(direct(sized, titled)), text(directOr(undefined, titled)), text(directOr(sized, titled)), text(directIf(false, sized, titled)), text(directIf(true, sized, titled)), show(directAnd(sized, titled)), show(directAnd(null, titled)), text(directArrow(titled)()));
console.log("slot json", JSON.stringify(direct(undefined, { title: "n" })), Object.keys(direct(undefined, titled)).join());
function named1(a: Sized | undefined, b: Titled): Sized { const x = a ?? b; return x; }
function named2(a: Sized | undefined, b: Titled): Sized { const x = a || b; return x; }
function named3(on: boolean, a: Sized, b: Titled): Sized { const x = on ? a : b; return x; }
function named4(a: Sized | undefined, b: Titled): string { let x = a ?? b; if (x === a) x = b; const l: Sized = x; return text(l); }
console.log("slot name", text(named1(undefined, titled)), text(named1(sized, titled)), text(named2(undefined, titled)), text(named3(false, sized, titled)), text(named3(true, sized, titled)), named4(sized, titled));
type Either = Sized | Titled;
function passed(x: Either): Sized { return x; }
function argued(x: Either): string { return text(x); }
function listed(x: Either): Sized[] { return [x, sized]; }
function stored(x: Either, into: { held: Sized; by: Record<string, Sized> }): void { into.held = x; into.by["k"] = x; }
function annotated(x: Either): string { const l: Sized = x; return text(l); }
function asserted(x: Either): string { return text(x as Sized); }
function narrowed(x: Either | string): Sized { if (typeof x === "string") return { title: x }; return x; }
function maybe(x: Either | undefined): Sized | undefined { return x; }
async function later(x: Either): Promise<Sized> { return x; }
const into: { held: Sized; by: Record<string, Sized> } = { held: sized, by: {} };
stored(titled, into);
console.log("slot union", text(passed(titled)), text(passed(sized)), argued(titled), listed(titled).map(text).join(), text(into.held), text(into.by["k"]!), annotated(titled), asserted(titled), text(narrowed(titled)), text(narrowed("own")), show(maybe(titled)), show(maybe(undefined)));
later(titled).then((l) => console.log("slot promise", text(l)));

// A property at a wider type is the same object there.
function wideSlot(a: Loosely | undefined, b: Counted): Loosely { return a ?? b; }
function wideParam(x: Loosely | Counted): Loosely { return x; }
const counted: Counted = { title: "c", size: 3 };
const viaSlot = wideSlot(undefined, counted); viaSlot.size = 8;
console.log("slot wider", counted.size, viaSlot === counted, wideParam(counted) === counted, show(wideParam({ title: "l", size: "big" })));

// A class instance beside an interface: its fields, and its methods.
function pageSlot(a: Sized | undefined, b: Page): Sized { return a ?? b; }
function pageParam(x: Sized | Page): Sized { return x; }
function greetSlot(on: boolean, a: Greets, b: Page): Greets { return on ? a : b; }
function greetParam(x: Greets | Page): Greets { const y = x; return y; }
const page = new Page("p");
class Card { constructor(public title: string) {} hi(): string { return "card " + this.title; } }
function greetEither(on: boolean, a: Page, b: Card): Greets { const g = on ? a : b; return g; }
const either = (x: Page | Card): string => { const g: Greets = x; return `${g.title} ${g.hi()}`; };
console.log("slot classes", greetEither(true, page, new Card("c")).hi(), greetEither(false, page, new Card("c")).hi(), either(page), either(new Card("d")));
console.log("slot class", text(pageSlot(undefined, page)), text(pageParam(page)), greetSlot(false, page, page).hi(), greetParam(page).hi());

// Neither arm is the slot's type, and a union slot.
interface Star { k: "star"; title: string }
interface Dot { k: "dot"; title: string }
interface AnyShape { k: string; title: string; note?: string }
interface FullDot { k: "dot"; title: string; note?: string }
interface FullStar { k: "star"; title: string; note?: string }
const star: Star = { k: "star", title: "x" };
const dot: Dot = { k: "dot", title: "y" };
function shapeSlot(on: boolean, a: Star, b: Dot): AnyShape { const s = on ? a : b; return s; }
function full(s: FullDot | FullStar): string { return s.k === "dot" ? `dot ${s.title}${s.note ?? ""}` : `star ${s.title}${s.note ?? ""}`; }
function toFull(s: Star | Dot): string { return full(s); }
console.log("slot others", show(shapeSlot(true, star, dot)), show(shapeSlot(false, star, dot)), toFull(star), toFull(dot));

// Types that hold themselves.
interface Leaf { v: number; next?: Leaf | string }
interface Tree { v: number; next?: Tree | string; tag?: string }
function tree(x: Leaf | Tree): Tree { return x; }
console.log("slot recursive", show(tree({ v: 1, next: { v: 2, next: { v: 3, next: "end" } } })));
