// Generic methods of a generic class, and of one that extends it.
class Store<T> {
  private kept: T[] = [];
  add(item: T) {
    this.kept.push(item);
    return { item, size: this.kept.length };
  }
  with<U>(other: U) {
    return { last: this.kept[this.kept.length - 1], other };
  }
  map<U>(f: (item: T) => U) {
    return { results: this.kept.map(f), from: this.kept };
  }
  static of<V>(value: V) {
    const made = new Store<V>();
    made.add(value);
    return { made, value };
  }
}
const s = new Store<number>();
console.log(s.add(4), s.add(5).size, s.with("o"), s.with([1]).other.length);
const m = s.map((i) => "n" + i);
console.log(m.results.join(), m.from.length, m);
const o = Store.of("v");
o.made.add("w");
console.log(o.value, o.made.add("x"));
class Words extends Store<string> {
  both(w: string) {
    return { first: this.add(w), again: this.with(w.length) };
  }
}
console.log(JSON.stringify(new Words().both("word")));
export {};
