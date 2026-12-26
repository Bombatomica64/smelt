// A subclass that asks more of a type parameter than the class above it, held
// at the class above, erased, taken back and printed.
class Dog {
  name: string;
  constructor(name: string) {
    this.name = name;
  }
}
class Stack<T> {
  items: T[] = [];
  push(item: T): void {
    this.items.push(item);
  }
  top(): T {
    return this.items[this.items.length - 1];
  }
}
class Kennel<D extends Dog> extends Stack<D> {
  top(): D {
    console.log("kennel", this.items[0].name);
    return this.items[0];
  }
}
class Tagged<A, N> extends Stack<A> {
  tag: N;
  constructor(tag: N) {
    super();
    this.tag = tag;
  }
  top(): A {
    console.log("tag", String(this.tag));
    return this.items[0];
  }
}
function last<T>(stack: Stack<T>): T {
  return stack.top();
}
function takenBack<T>(value: unknown): Stack<T> {
  return value as Stack<T>;
}
function through<T>(stack: Stack<T>): T {
  const erased: unknown = stack;
  const again = erased as Stack<T>;
  again.push(stack.top());
  return last(again);
}
const kennel = new Kennel<Dog>();
kennel.push(new Dog("rex"));
kennel.push(new Dog("ann"));
const tagged = new Tagged<string, number>(4);
tagged.push("x");
tagged.push("y");
console.log(last(kennel).name, last(tagged));
console.log(through(kennel).name, through(tagged), kennel.items.length, tagged.items.length);
const back = takenBack<Dog>(kennel);
back.push(new Dog("bob"));
console.log(back.top().name, kennel.items.length, back === kennel);
const held: unknown[] = [kennel, tagged];
const first = held[0] as Stack<Dog>;
console.log(first.top().name, first instanceof Kennel, held[1] instanceof Kennel);
const numbers = new Stack<number>();
numbers.push(3);
const erasedNumbers: unknown = numbers;
console.log((erasedNumbers as Stack<number>).top() + 1);
const shown: Stack<Dog>[] = [kennel, new Stack<Dog>()];
console.log(shown[0], shown[1], numbers);
