interface TextRespond {
  (text: string, status?: number, headers?: Record<string, string>): string;
  (text: string, init?: { a: number }): string;
}
class Ctx {
  #p = 1;
  get text(): TextRespond {
    return (text: string, arg?: number | { a: number }, headers?: Record<string, string>): string => {
      return text + this.#p + (arg === undefined) + (headers === undefined);
    };
  }
}
const compose = (n: number): ((c: Ctx, next?: () => number) => number) => {
  return (c, next) => n + (next ? next() : 0);
};
function counts(...xs: unknown[]): number { return xs.length; }
const held: (c: Ctx, next?: () => number) => number = counts;
const h2: (a: string, b?: number) => unknown = counts;
const run = (h: (c: Ctx) => string) => h(new Ctx());
console.log(run((c) => c.text("a")));
const composed = compose(3);
console.log(composed(new Ctx()), held(new Ctx()), h2("a"));
export {};
