// Private static members used on untyped values.
const show = (name: string, use: () => unknown): void => {
  try {
    console.log(name, use());
  } catch (error) {
    console.log(name, error instanceof TypeError, (error as Error).message);
  }
};
class Counter {
  static #count = 5;
  static #label: string | null = null;
  static #double = (n: number): number => n * 2;
  static #level = 1;
  static get #next(): number { return Counter.#count + 1; }
  static set #next(value: number) { Counter.#count = value * 10; }
  static #add(by: number): number { Counter.#count += by; return Counter.#count; }
  #own = 1;
  static read(o: any): any { return o.#count; }
  static write(o: any): any { o.#count = 7; return Counter.#count; }
  static plus(o: any): any { o.#count += 2; return o.#count; }
  static step(o: any): any { return [o.#count++, ++o.#count, o.#count--].join(); }
  static fill(o: any): any { o.#label ??= "set"; o.#label ??= "again"; return o.#label; }
  static call(o: any): any { return o.#add(3); }
  static field(o: any): any { return o.#double(4); }
  static getter(o: any): any { return o.#next; }
  static setter(o: any): any { o.#next = 2; return Counter.#count; }
  static optional(o: any): any { return typeof o === "function" ? o.#level : "none"; }
  static own(o: any): any { o.#own += 2; return o.#own; }
  static typed(o: typeof Counter): number { return o.#count; }
  static once(make: () => any): any { make().#count += 1; return Counter.#count; }
}
class Other extends Counter {}
let made = 0;
const uses: [string, (o: any) => unknown][] = [
  ["read", Counter.read], ["write", Counter.write], ["plus", Counter.plus], ["step", Counter.step],
  ["fill", Counter.fill], ["call", Counter.call], ["field", Counter.field], ["getter", Counter.getter],
  ["setter", Counter.setter], ["optional", Counter.optional], ["own", Counter.own],
];
const values: any[] = [Counter, new Counter(), Other, {}, null, undefined, 5];
values.forEach((value, at) => {
  for (const [name, use] of uses) show(name + " " + at, () => use(value));
});
show("typed", () => Counter.typed(Counter));
show("once", () => Counter.once(() => { made++; return Counter; }));
console.log(made);
