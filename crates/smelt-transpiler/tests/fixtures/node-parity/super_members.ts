class GetterA { n = 1; get label(): string { return "a" + this.n; } }
class GetterB extends GetterA { override get label(): string { return "b+" + super.label; } }
class GetterC extends GetterB { override get label(): string { return "c+" + super.label; } }
class GetterD extends GetterC {}
class GetterE extends GetterD { override get label(): string { const s = super.label; return `e+${s}`; } }
function getterRows(): void {
console.log(new GetterB().label, new GetterC().label, new GetterD().label, new GetterE().label);
const xs: GetterA[] = [new GetterA(), new GetterB(), new GetterC(), new GetterD(), new GetterE()];
console.log(xs.map((x) => x.label).join());
}
getterRows();

class SetterA { raw = 0; get v(): number { return this.raw; } set v(x: number) { this.raw = x * 2; } }
class SetterB extends SetterA { override get v(): number { return super.v + 100; } override set v(x: number) { super.v = x + 1; } }
class SetterC extends SetterB { override get v(): number { return super.v + 1000; } override set v(x: number) { super.v = x + 10; } }
function setterRows(): void {
const b = new SetterB(); b.v = 5; console.log(b.raw, b.v);
const c = new SetterC(); c.v = 5; console.log(c.raw, c.v); c.v += 1; console.log(c.raw, c.v);
const a: SetterA = c; a.v = 1; console.log(a.v, c.raw);
}
setterRows();

class CompoundA { raw = 0; get v(): number { return this.raw; } set v(x: number) { this.raw = x; } }
class CompoundB extends CompoundA { override get v(): number { return -1; } override set v(x: number) { console.log("own", x); }
 up(): number { super.v += 3; super.v++; const r = super.v--; const q = (super.v = 40); [super.v] = [7]; return r + q + super.v; } }
function compoundRows(): void {
const b = new CompoundB(); console.log(b.up(), b.raw, b.v);
}
compoundRows();

class LogicalA { raw: string | undefined; get v(): string | undefined { return this.raw; } set v(x: string | undefined) { this.raw = x; } }
class LogicalB extends LogicalA { override get v(): string | undefined { return "own"; } override set v(x: string | undefined) { this.raw = "own " + x; }
 fill(): string { super.v ??= "one"; super.v ??= "two"; super.v &&= super.v + "!"; return super.v ?? "none"; } }
function logicalRows(): void {
const b = new LogicalB(); console.log(b.fill(), b.raw, b.v);
}
logicalRows();

class InotherA { get label(): string { return "a"; } get size(): number { return 4; } }
class InotherB extends InotherA { override get label(): string { return "b"; } show(): string { const f = () => super.label; return f() + this.label + super.label.length + super.size; }
 override get size(): number { return super.size > 3 ? super.size * 2 : 0; } }
function inotherRows(): void {
console.log(new InotherB().show(), new InotherB().size);
}
inotherRows();

class GenericA<T> { constructor(protected item: T) {} get value(): T { return this.item; } }
class GenericB extends GenericA<number> { override get value(): number { return super.value + 1; } }
class GenericC<U> extends GenericA<U[]> { override get value(): U[] { return [...super.value, ...super.value]; } }
function genericRows(): void {
console.log(new GenericB(1).value, new GenericC(["x"]).value.join());
}
genericRows();

class GenmethodA<T> { constructor(protected item: T) {} get2(): T { return this.item; } put(x: T): T { this.item = x; return x; } }
class GenmethodB extends GenmethodA<number> { override get2(): number { return super.get2() + 1; } override put(x: number): number { return super.put(x * 2) + super.put(x); } }
class GenmethodC<U> extends GenmethodA<U[]> { override get2(): U[] { return super.get2().slice(1); } }
class GenmethodD extends GenmethodC<string> { override get2(): string[] { return super.get2().map((s) => s.toUpperCase()); } }
function genmethodRows(): void {
const b = new GenmethodB(1); console.log(b.get2(), b.put(4), b.get2(), new GenmethodD(["x", "y"]).get2().join());
}
genmethodRows();

class FnA { get ask(): (n: number) => number { return (n) => n + 1; } }
class FnB extends FnA { override get ask(): (n: number) => number { return (n) => super.ask(n) * 2; } }
function fnRows(): void {
console.log(new FnB().ask(3));
}
fnRows();

class OptionalA { get next(): { name: string } | undefined { return { name: "n" }; } }
class OptionalB extends OptionalA { override get next(): { name: string } | undefined { return undefined; } peek(): string { return super.next?.name ?? "none"; } mine(): string { return this.next?.name ?? "none"; } }
function optionalRows(): void {
console.log(new OptionalB().peek(), new OptionalB().mine());
}
optionalRows();

class BracketA { get label(): string { return "a"; } run(): string { return "ra"; } }
class BracketB extends BracketA { override get label(): string { return "b" + super["label"]; } override run(): string { return "rb" + super["run"](); } }
function bracketRows(): void {
console.log(new BracketB().label, new BracketB().run());
}
bracketRows();

class ThrowsA { get v(): number { throw new Error("base"); } }
class ThrowsB extends ThrowsA { override get v(): number { try { return super.v; } catch (e) { return e instanceof Error ? e.message.length : -1; } } }
function throwsRows(): void {
console.log(new ThrowsB().v);
}
throwsRows();

class SetonlyA { raw = 1; set v(x: number) { this.raw = x; } }
class SetonlyB extends SetonlyA { override set v(x: number) { super.v = x * 3; } }
function setonlyRows(): void {
const b = new SetonlyB(); b.v = 4; console.log(b.raw);
}
setonlyRows();

class CtorA { get label(): string { return "a"; } set tag(x: string) { console.log("A.tag", x); } }
class CtorB extends CtorA { seen: string; constructor() { super(); this.seen = super.label; super.tag = "t"; } override get label(): string { return "b"; } override set tag(x: string) { console.log("B.tag", x); } }
function ctorRows(): void {
console.log(new CtorB().seen);
}
ctorRows();

class MethodA { n: number; constructor(n: number) { this.n = n; } run(k: number): number { return this.n * k; } name(): string { return "A"; } }
class MethodB extends MethodA { override run(k: number): number { return super.run(k) + 1; } override name(): string { return "B" + super.name(); } }
class MethodC extends MethodB { override run(k: number): number { return super.run(k + 1) + 10; } override name(): string { return "C" + super.name(); } }
function methodRows(): void {
const c = new MethodC(2); console.log(c.run(3), c.name()); const a: MethodA = c; console.log(a.run(3), a.name());
}
methodRows();

class MethodvalueA { run(k: number): number { return k; } }
class MethodvalueB extends MethodvalueA { override run(k: number): number { return -k; } both(): number[] { const f = super.run; return [f(3), this.run(3), [1, 2].map(super.run).length]; } }
function methodvalueRows(): void {
console.log(new MethodvalueB().both().join());
}
methodvalueRows();

abstract class MixedShape { abstract area(): number; get info(): string { return `area ${this.area()}`; } describe(prefix = "a"): string { return prefix + this.info; } }
class MixedSquare extends MixedShape { constructor(private side: number) { super(); } area(): number { return this.side ** 2; }
 override get info(): string { return "square " + super.info; } override describe(prefix?: string): string { return super.describe(prefix) + "!"; } }
class MixedTile extends MixedSquare { override area(): number { return super.area() + 1; } override get info(): string { return [super.info, "tile"].join("/"); } }
function mixedRows(): void {
for (const s of [new MixedSquare(2), new MixedTile(3)] as MixedShape[]) console.log(s.info, s.describe(), s.describe("x"));
}
mixedRows();

class ArrowA { constructor(public tag: string) {} get label(): string { return "a" + this.tag; } run(k: number): number { return k + this.tag.length; } set width(n: number) { this.tag += n; } }
class ArrowB extends ArrowA { override get label(): string { return "b"; } override run(k: number): number { return -k; } later(): () => string { return () => super.label + super.run(2); } each(xs: number[]): number[] { return xs.map((x) => super.run(x)); } widen(xs: number[]): void { xs.forEach((x) => { super.width = x; }); } deep(): () => () => string { return () => () => super.label; } }
function arrowRows(): void {
const b = new ArrowB("x"); const f = b.later(); console.log(f(), b.each([1, 2]).join()); b.widen([3, 4]); console.log(f(), b.deep()()(), b.label);
}
arrowRows();
