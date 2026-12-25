// An object of a generic class goes out erased and comes back at type arguments it was
// not built at. It is the same object: every member answers as it does on the original.
const key: unique symbol = Symbol("key");

class Some<T> {
  runs = 0;
  constructor(public value: T) {}
  [key](): { match: (input: unknown) => boolean } {
    return { match: (input) => input instanceof Some && input.value === this.value };
  }
  get twice(): T[] { this.runs += 1; return [this.value, this.value]; }
  same(): this { this.runs += 1; return this; }
  put(value: T): Some<T> { this.value = value; return this; }
  many(...values: T[]): number { this.runs += values.length; return values.length; }
  need(value: T): T { if (this.runs > 5) throw new TypeError("enough"); this.runs += 1; return value; }
  *each(): Generator<T> { this.runs += 1; yield this.value; yield this.value; }
  *[Symbol.iterator](): Generator<T> { this.runs += 1; yield this.value; }
  async wait(): Promise<T> { await null; this.runs += 1; return this.value; }
  async store(value: T): Promise<void> { await null; this.value = value; }
  async *later(): AsyncGenerator<T> { this.runs += 1; yield this.value; }
}

// ts-pattern: the pattern is compared through its symbol-keyed method.
function matches(pattern: any, value: any): boolean { return pattern[key]().match(value); }

const built = new Some<number | string>(12);
const untyped: any = built;
const seen: Some<number> = untyped;
const wide: Some<unknown> = untyped;
console.log(matches(new Some(12), built), matches(new Some(7), seen), matches(seen, wide));
console.log((seen as unknown) === built, (seen as unknown) === wide, seen instanceof Some);
seen.value = 13;
console.log(built.value, wide.value, seen.twice, built.runs, wide.twice, built.runs);
console.log((seen.same() as unknown) === built, (seen.put(5) as unknown) === built, built.value);
console.log(seen.many(1, 2), wide.many("a"), built.runs);
try { seen.need(3); } catch (error) { console.log((error as Error).name, (error as Error).message); }
console.log([...seen.each()], [...seen], built.runs);
for (const one of wide) console.log(one, built.runs);

class Tagged<T> extends Some<T> {
  constructor(value: T, public tag: string) { super(value); }
  override put(value: T): Some<T> { this.runs += 10; return super.put(value); }
}
const tagged = new Tagged<number | string>("t", "tag");
const untypedTagged: any = tagged;
const base: Some<string> = untypedTagged;
console.log(base.put("u").value, tagged.value, tagged.runs, base instanceof Tagged);

async function main(): Promise<void> {
  console.log(await seen.wait(), await wide.wait(), built.runs);
  await seen.store(4);
  console.log(built.value);
  for await (const one of seen.later()) console.log(one, built.runs);
}
main();
