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
