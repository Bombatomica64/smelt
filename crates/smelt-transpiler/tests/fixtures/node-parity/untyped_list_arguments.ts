// A plain `unknown[]` parameter given an untyped value holds that list; only a
// rest parameter gathers its arguments into one.
function count(items: unknown[]): number { return items.length; }
function second(first: string, items: unknown[]): string { return `${first} ${items.length}`; }
function last(items: readonly unknown[]): unknown { return items[items.length - 1]; }
function many(...items: unknown[]): number { return items.length; }
function manyAfter(first: string, ...items: unknown[]): string { return `${first} ${items.length}`; }
function grow(items: unknown[]): void { items.push("new"); }
const a: any = [1, 2, 3];
const none: any = [];
console.log(count(a), second("x", a), last(a), many(a), manyAfter("x", a));
console.log(count(none), second("x", none), last(none), many(none), many(...none), many(...a));
grow(a);
console.log(a.length, a);
const nested: any = [[1], [2]];
console.log(count(nested), count(nested[0]), last(nested));
class Box { constructor(public items: unknown[]) {} size(more: unknown[]): number { return this.items.length + more.length; } static of(items: unknown[]): number { return items.length; } }
console.log(new Box(a).size(a), Box.of(a));
