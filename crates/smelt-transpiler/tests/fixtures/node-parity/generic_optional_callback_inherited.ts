class Rule<T, K extends string> {
  limit: T;
  readonly key: K;
  onHit?: (value: T, key: K) => string;
  constructor(limit: T, key: K) { this.limit = limit; this.key = key; }
  test(value: T): boolean { return value === this.limit; }
  each(values: T[], visit: (value: T) => boolean): number { let n = 0; for (const v of values) if (visit(v)) n++; return n; }
  run(value: T): string { return this.test(value) ? (this.onHit ? this.onHit(value, this.key) : "hit") : "miss"; }
}
class Named<U> extends Rule<U, "n"> {
  constructor(limit: U) { super(limit, "n"); }
  test(value: U): boolean { return super.test(value); }
}
class Num extends Named<number> {
  constructor() { super(3); }
  test(value: number): boolean { return value > this.limit; }
}
class Even extends Num { test(value: number): boolean { return value % 2 === 0 && super.test(value); } }
const all: any[] = [new Named("a"), new Num(), new Even()];
for (const one of all) one.onHit = (v: any, k: any) => `${k}:${v}`;
console.log(all[0].run("a"), all[0].test("b"), all[1].run(4), all[1].test(1), all[2].run(4), all[2].run(5));
const back = all[2] as Num;
console.log(back.run(6), back.onHit!(1, "n"), back.each([1, 2, 5, 8], (v) => back.test(v)), back === all[2]);
const loose = all[1] as Rule<unknown, string>;
console.log(loose.run(9), loose.test(2));
const rule: Rule<number, "n"> = new Even();
rule.onHit = (v) => `typed ${v + 1}`;
const u: any = rule;
console.log(u.run(8), u.onHit(2, "n"), rule.run(7));
