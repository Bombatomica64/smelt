// An optional function that a test, a copy or `!` says is present, given to a
// parameter that only calls it.
export {};
type Num = (value: number) => number;
class Holder { maybe?: Num; }
function apply(fn: (value: number) => number, value: number): number { return fn(value); }
function loosely(fn: (value: any) => any, value: any): any { return fn(value); }
const holder = new Holder();
holder.maybe = (value) => value + 1;
if (holder.maybe) console.log(apply(holder.maybe, 1), loosely(holder.maybe, 2));
const held = holder.maybe;
if (held) console.log(apply(held, 3), loosely(held, 4));
const nullable: (Num | null | undefined)[] = [null, undefined, (value) => value * 10];
for (const each of nullable) console.log(each ? apply(each, 9) : each);
console.log(apply(holder.maybe!, 5), loosely(holder.maybe!, 6));
function generic<T>(fn: (value: T) => T, value: T): T { return fn(value); }
function twice<T, U>(fn: (value: T, times: number) => U, value: T): U[] { return [fn(value, 1), fn(value, 2)]; }
if (holder.maybe) console.log(generic(holder.maybe, 7), twice(holder.maybe, 8).join());
const options: { map?: (value: string) => string } = { map: (value) => value + "!" };
if (options.map) console.log(["a", "b"].map(options.map).join(), generic(options.map, "c"));
const log = (hook?: (text: string) => void): void => { if (hook) ["x", "y"].forEach(hook); };
log(); log((text) => console.log(text));
