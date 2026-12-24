// A function handed through a generic call and called as a method.
function wrap<T extends (...args: any[]) => any>(value: T): T {
  return value;
}
const validate = wrap((value: number) => value + 1);
const validators = { validate, tag: "v" };
const run = (value: number): number => validators.validate(value);
const describeSelf = wrap(function (this: { tag: string }, n: number): string {
  return `${this.tag}${n}`;
});
const holder = { tag: "h", describeSelf };
function viaHolder(n: number): string {
  return holder.describeSelf(n);
}
const table = { a: [1, 2], o: { k: 1 }, n: 3 };
const values = Object.values(table);
function readValues(): string {
  return JSON.stringify(values) + String(values[0] === table.a);
}
console.log(run(1), viaHolder(2), readValues());
Object.assign(globalThis, { hosted: (n: number): number => n * 7 });
declare function hosted(n: number): number;
function useHosted(): number {
  return hosted(3) + 1;
}
console.log(useHosted());
export {};
