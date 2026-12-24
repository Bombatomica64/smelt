// An object may own `b` at a type that `Opt` does not have, hidden by the type in
// between. A test of `b` answers what JavaScript answers.
interface Own { a: number; b: number }
interface Bare { a: number }
interface Opt { a: number; b?: string }
function tested(s: Bare): string { const t: Opt = s; return [typeof t.b === "string", t.b === "x", t.a].join(); }
function narrow(u: Own): Bare { return u; }
function generic<T extends Bare>(value: T): Bare { return value; }
function several(all: Bare[]): string { return all.map((one) => tested(one)).join(" "); }
class Held { b = 5; constructor(public a: number) {} }
class Method { constructor(public a: number) {} b(): number { return this.a; } }
const own: Own = { a: 1, b: 5 };
const any: any = { a: 2, b: 5 };
const fromAny: Bare = any;
const erased: unknown = own;
const parsed: Bare = JSON.parse('{"a":3,"b":5}');
const spread: Bare = { ...own };
const assigned: Bare = Object.assign({ a: 0 }, own);
const all: Own[] = [own, { a: 4, b: 6 }];
console.log(tested(narrow(own)), tested(fromAny), tested(erased as Bare), tested(parsed));
console.log(tested(spread), tested(assigned), tested(generic(own)), several(all));
console.log(tested(new Held(7)), tested(new Method(8)), tested({ a: 9 }));
export {};
