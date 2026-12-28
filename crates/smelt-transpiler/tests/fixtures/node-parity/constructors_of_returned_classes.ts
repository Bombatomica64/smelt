// What `constructor` answers for an instance of a class made by a function.
function make(tag: string) {
  class Item { constructor(public n: number, public m = 2) {} copy() { return new (this.constructor as new (n: number) => Item)(this.n + 1); } tag() { return tag; } }
  class Special extends Item { extra() { return "x" + this.n; } }
  return { Item, Special };
}
const one = make("one"), two = make("two");
const a = new one.Item(1), b = new one.Special(5), c = new two.Item(1);
console.log(a.constructor === one.Item, a.constructor === two.Item, a.constructor === c.constructor, c.constructor === two.Item);
console.log(b.constructor === one.Special, b.constructor === one.Item, b instanceof one.Item, b instanceof two.Item, b.constructor.name);
console.log(a.copy().n, a.copy().tag(), a.copy() instanceof one.Item, b.copy() instanceof one.Special);
const mixed: unknown[] = [a, b, c, { constructor: 5 }, {}];
console.log(mixed.map((value) => (value as object).constructor === one.Item));
console.log(Object.keys(a), JSON.stringify(b), one.Item.length, one.Special.length, (one.Item as any).length);
const byClass = new Map<unknown, string>([[one.Item, "one"], [two.Item, "two"]]);
console.log(byClass.get(a.constructor), byClass.get(c.constructor), byClass.get(b.constructor));
