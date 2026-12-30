// Every call that names a receiver is inside a closure.
class Counter {
  constructor(public label: string, public count: number) {}
  show(by: number): string { return `${this.label}:${this.count + by}`; }
}
const one = new Counter("one", 10);
const other = new Counter("other", 20);
function print(name: string, value: () => unknown): void { console.log(name, value()); }
print("call", () => one.show.call(other, 1));
print("literal", () => one.show.call({ label: "literal", count: 7 } as any, 1));
print("bind", () => one.show.bind(other)(2));
