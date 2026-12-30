// A class instance seen at `unknown` answers a method with a camel-case name, and a getter, from the object it is.
class Shelf<T> {
  items: T[] = [];
  put(item: T): void {
    this.items.push(item);
  }
  itemCount(): number {
    return this.items.length;
  }
  firstItem(): T {
    return this.items[0]!;
  }
  putFirst(item: T): void {
    this.items.unshift(item);
  }
  get isEmpty(): boolean {
    return this.items.length === 0;
  }
}
const words = new Shelf<string>();
words.put("a");
words.put("b");
const wide: Shelf<unknown> = words;
wide.putFirst("c");
console.log(wide.itemCount(), wide.firstItem(), wide.isEmpty, words.itemCount(), words.firstItem());
