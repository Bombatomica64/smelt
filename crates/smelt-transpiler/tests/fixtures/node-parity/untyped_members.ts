// What an object of type `any` is asked for: accessors, methods that return functions,
// an argument left out, the absent end of a slice.
type Json = string | number | boolean | null | Json[] | { [key: string]: Json };
interface Say {
  <T extends Json | {}>(value: T, code?: number): string;
}
class Context {
  #code = 200;
  get fooBar(): number {
    return 1;
  }
  set fooBaz(value: number) {
    console.log("set", value);
  }
  get json(): Say {
    return (value: any, code?: number) => JSON.stringify(value) + (code ?? this.#code);
  }
  get status(): (code: number) => void {
    return (code) => {
      this.#code = code;
    };
  }
  get maybe(): ((text: string) => string) | undefined {
    return this.#code > 250 ? undefined : (text) => text + this.#code;
  }
  adder(n: number): (m: number) => number {
    return (m) => n + m + this.#code;
  }
  list(): ((x: number) => number)[] {
    return [(x) => x + 1, (x) => x * this.#code];
  }
  tell(name: string, extra?: string | null): string {
    return `${name} ${extra === undefined} ${extra}`;
  }
}
const context: any = new Context();
context.fooBaz = 4;
console.log(context.fooBar, context.tell("a"), context.tell("a", null), context.tell("a", "b"));
console.log(context.json({ a: [1, null] }), context.json("s", 4), context.maybe("q"), context.adder(2)(3));
context.status(300);
console.log(context.maybe, context.list()[1](2), context.json(null));

function text(big?: bigint, symbol?: symbol, n?: number): string {
  return [String(big), String(symbol), String(n), big === undefined, `${big}`].join("|");
}
const holder: any = { text };
console.log(text(7n, Symbol("q"), 2), text(), holder.text(7n, Symbol("q"), 3));
const key = (k?: PropertyKey) => String(k);
console.log(key("a"), key(), key(Symbol("z")), key(3));

function cut(value: any, from: any, to?: any): any {
  return value.slice(from, to);
}
console.log(cut("abcd", 1), cut([1, 2, 3], 1), cut([1, 2, 3], undefined, -1), cut("abcd", 0, null), cut("abcd", "1", "3"));
function until(url: string): string[] {
  const end = url.indexOf("&", 3);
  return [url.slice(1, end === -1 ? void 0 : end), url.slice(1, undefined)];
}
console.log(until("abcdef"), until("abcd&ef"));

// The text a string method asks for is made of whatever is given.
const five: any = 5;
const none: any = undefined;
console.log("a5".includes(five), "5a".startsWith(five), "a5".endsWith(five), "x undefined".includes(none), "1,2".startsWith([1, 2] as any));
console.log("a".padStart(4, five), "a5a".split(five).length, "a5b5".lastIndexOf(five), "null".indexOf(null as any));
console.log("a b\tc".replace(/[\t ]/g, encodeURIComponent));
try {
  console.log("x\ud800".replace(/[^x]/g, encodeURIComponent));
} catch (error) {
  console.log((error as Error).name);
}
