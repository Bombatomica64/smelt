// A generator a subclass inherits from a generic base, driven through `any`.
class Bag<T> {
  constructor(public items: T[]) {}
  *[Symbol.iterator]() {
    for (const item of this.items) yield item;
  }
}
class Numbers extends Bag<number> {}
class Lists<V> extends Bag<V[]> {}
class Talk<T, U> {
  constructor(public first: T, public last: U) {}
  *each(): Generator<T, U, T> {
    const got = yield this.first;
    yield got;
    return this.last;
  }
}
class Middle<V> extends Talk<V[], string> {}
class Leaf extends Middle<number> {}

const numbers: any = new Numbers([1, 5, 3]);
console.log([...numbers], Math.max(...numbers));
const [first, second] = numbers;
console.log(first, second);
for (const item of numbers) console.log("item", item);
const lists: any = new Lists<string>([["a"], ["b", "c"]]);
console.log([...lists].length, [...lists][1]);
const leaf: any = new Leaf([1, 2], "end");
const steps = leaf.each();
console.log(steps.next(), steps.next([5]), steps.next(), steps.next());
const middle: any = new Middle<string>(["q"], "fin");
console.log(middle.each().return("early"), [...middle.each()].length);
