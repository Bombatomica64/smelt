// Imported decorators on generic, private, async, rest, destructured, computed and quoted methods.
import { note, seen, traced } from "./tools.ts";
const KEY = Symbol("key");
class Shape<T> {
  constructor(readonly value: T) {}
  @traced read(extra = 1): T { note; return this.value; }
  @note @traced #secret(n: number) { return n * 2; }
  open(n: number): number { return this.#secret(n); }
  @note async later(n: number): Promise<number> { await null; return n + 1; }
  @traced async soon(n: number) { return n + 2; }
  @traced sum(...ns: number[]): number { return ns.reduce((a, b) => a + b, 0); }
  @traced pair({ a, b }: { a: number; b: number }, [c]: [string]): string { return `${a}${b}${c}`; }
  @note [KEY](): string { return "key"; }
  @note "two words"(): number { return 2; }
}
class Louder extends Shape<string> {
  @traced override read(): string { return super.read(2).toUpperCase(); }
}
const s = new Shape(4);
console.log(s.read(3), s.open(5), s.sum(1, 2, 3), s.pair({ a: 1, b: 2 }, ["x"]), s[KEY](), s["two words"](), new Louder("hi").read());
console.log(await s.later(1), await s.soon(1));
console.log(seen.join("\n"));
function make(tag: string) {
  class Local { @traced tag(): string { return tag; } @note other(): string { return tag; } }
  return new Local();
}
console.log(make("a").tag(), make("b").tag(), seen.length);
export {};
