interface Some<T> { kind: "some"; value: T }
interface None { kind: "none" }
type Opt<T> = Some<T> | None;
function none<T>(): Opt<T> { return { kind: "none" }; }
function two<T>(value: T): Opt<T>[] { return [none<T>(), { kind: "some", value }]; }
function one<T>(value: T): Opt<T> { const x = none<T>(); return x.kind === "none" ? { kind: "some", value } : x; }
function other<U>(value: U): Opt<U>[] { return [none<U>(), { kind: "some", value }]; }
console.log(two(1).length, one("a").kind, other(2).length);
function gone(): number | null { return null; }
class Held<T> { item: Opt<T>; list: Opt<T>[]; constructor(item: Opt<T>, list: Opt<T>[]) { this.item = item; this.list = list; } }
function hold<T>(value: T): Held<T> { return new Held({ kind: "some", value } as Opt<T>, [none<T>(), none()]); }
console.log(hold(gone()), hold("s"));
