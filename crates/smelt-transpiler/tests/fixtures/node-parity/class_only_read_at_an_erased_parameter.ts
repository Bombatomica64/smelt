// A class seen at an erased parameter and only read there, changed by its own program.
function crosses<A, B>(from: A, into: B[]): void { into.push(from as unknown as B); }
class Tally<V> {
  constructor(public last: V) {}
  put(value: V): void { this.last = value; }
  get(): V { return this.last; }
}
function look<T, U>(tally: Tally<T>, items: T[], into: U[], then: () => void): string {
  crosses(items[9], into);
  const before = tally.get();
  then();
  return `${before} ${tally.get()} ${tally.last}`;
}
const tally = new Tally("a");
console.log(look(tally, ["x"], [1], () => tally.put("b")), tally.last);
