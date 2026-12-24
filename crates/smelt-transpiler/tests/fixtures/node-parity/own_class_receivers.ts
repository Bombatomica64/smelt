class Shelf<T> {
  items: T[] = [];
  addAll(items: T[]): this { this.items.push(...items); return this; }
  add(item: T): Shelf<T> { this.items.push(item); return this; }
  static of<U>(first: Shelf<U>, items: U[]): Shelf<U> { return first.addAll(items); }
  static one<U>(first: Shelf<U>, item: U): Shelf<U> { return first.add(item); }
  into<V>(other: Shelf<V>, item: V): Shelf<V> { return other.add(item).addAll([item]); }
}
const s = new Shelf<number>();
console.log(Shelf.of(s, [1, 2]) === s, Shelf.one(s, 3).items, new Shelf<string>().into(s, 4).items);
