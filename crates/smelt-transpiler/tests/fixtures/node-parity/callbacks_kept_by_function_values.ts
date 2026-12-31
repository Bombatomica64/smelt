// A callback given to a function value, itself or in a closure, may be kept.
interface Ctx { add(f: () => void): void }
const kept: (() => void)[] = [];
const ctx: Ctx = { add(f) { kept.push(f); } };
function whole(value: () => void, context: Ctx): void { context.add(value); }
function nested(value: () => string, run: (f: () => string) => string): string { return [1].map((n) => run(() => value() + n)).join(); }
function local(value: () => string): string { const run = (f: () => string) => f(); return run(() => value() + "l"); }
class Bag { fs: (() => void)[] = []; add(f: () => void) { this.fs.push(f); } }
function method(value: () => void, bag: Bag): void { bag.add(() => value()); }
function inner(value: () => string, context: Ctx): void { const later = () => { context.add(() => { console.log(value()); }); }; later(); }
whole(() => { console.log("w"); }, ctx); inner(() => "i", ctx);
const bag = new Bag(); method(() => { console.log("m"); }, bag);
for (const k of kept) k(); for (const f of bag.fs) f();
console.log(nested(() => "n", (f) => f()), local(() => "v"));
