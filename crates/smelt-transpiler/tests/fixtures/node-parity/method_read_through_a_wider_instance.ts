// A method read as a value through a wider instance writes the object it is read from.
class Holder<V> {
  value: V;
  constructor(value: V) {
    this.value = value;
  }
  set(value: V): void {
    this.value = value;
  }
}

const narrow = new Holder<number>(3);
const wide: Holder<unknown> = narrow;
const set = wide.set.bind(wide);
set("bound");
console.log(`${narrow.value}`);
