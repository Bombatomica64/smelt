// A private member used on an untyped value is one of the class around it.
class Account {
  #total = 0;
  #log: string[] = [];
  #onChange: (n: number) => string = (n) => `now ${n}`;
  static #opened = 0;
  name: string;
  constructor(name: string) { this.name = name; Account.#opened += 1; }
  #note(text: string): number { return this.#log.push(text); }
  get #size(): number { return this.#log.length; }
  add(n: number): void { this.#total += n; }
  total(): number { return this.#total; }
  read(other: any): number { return other.#total; }
  write(other: any, n: number): void { other.#total = n; }
  bump(other: any): void { other.#total += 1; }
  note(other: any, text: string): number { return other.#note(text); }
  size(other: any): number { return other.#size; }
  changed(other: any): string { return other.#onChange(3); }
  same(other: unknown): boolean { return other instanceof Account && other.#total === this.#total; }
  static opened(): number { return Account.#opened; }
}
const a = new Account("a"), b = new Account("b");
b.add(5);
console.log(a.read(b), a.same(b));
a.write(b, 9); console.log(b.total(), a.read(b));
a.bump(b); console.log(b.total());
console.log(a.note(b, "x"), a.note(b, "y"), a.size(b), a.size(a), a.changed(b));
a.write(b, 0); console.log(a.same(b), a.same({}), a.same(null), Account.opened());
const attempts: ((v: any) => unknown)[] = [
  (v) => a.read(v), (v) => a.write(v, 1), (v) => a.bump(v), (v) => a.note(v, "z"), (v) => a.size(v),
];
for (const value of [{}, 5, [1]] as any[]) {
  for (const attempt of attempts) {
    try { console.log(attempt(value)); } catch (e) { console.log(e instanceof TypeError, (e as Error).message); }
  }
}
for (const value of [null, undefined] as any[]) {
  for (const attempt of attempts) {
    try { console.log(attempt(value)); } catch (e) { console.log(e instanceof TypeError); }
  }
}
