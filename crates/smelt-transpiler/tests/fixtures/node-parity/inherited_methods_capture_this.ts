class Base {
  list = [1, 2];
  off(): () => void { return () => { this.list = this.list.filter((one) => one !== 1); }; }
  size(): number { const me = this; return me.list.length; }
}
class Derived extends Base { extra = 1; }
class Holder<T> {
  list: T[] = [];
  add(value: T): () => void { this.list.push(value); return () => { this.list = this.list.filter((one) => one !== value); }; }
  size(): number { const me = this; return me.list.length; }
}
class Words extends Holder<string> { loud(): string { return this.list.join().toUpperCase(); } }
const derived = new Derived();
derived.off()();
console.log(derived.size(), derived.list);
const words = new Words();
const undo = words.add("a");
words.add("b");
undo();
console.log(words.size(), words.loud());
