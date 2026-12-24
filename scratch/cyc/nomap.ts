class A { constructor(public b: B) {} }
class B { constructor(public a: A) {} }
function first<T>(items: T[]): T { return items[0]!; }
const l: A[] = [];
const m = new Map<string, A>();
console.log(m.get("a"), first(l) === undefined);
