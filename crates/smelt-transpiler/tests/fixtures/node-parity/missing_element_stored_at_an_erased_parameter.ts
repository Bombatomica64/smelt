// A missing element stored by a method, in a class that the erased function alone writes.
function crosses<A, B>(from: A, into: B[]): void { into.push(from as unknown as B); }
class Slot<V> { constructor(public value: V) {} set(value: V): void { this.value = value; } }
class Plain<V> { value: V; constructor(value: V) { this.value = value; } }
class Two<V> { a: V; b: number = 1; constructor(a: V) { this.a = a; } }
function clear<T, U>(slot: Slot<T>, plain: Plain<T>, two: Two<T>, items: T[], into: U[]): void {
  slot.set(items[items.length]!); plain.value = items[items.length]!; two.a = items[items.length]!; crosses(plain.value, into);
}
const slot = new Slot("a"); const plain = new Plain("b"); const two = new Two("c");
clear(slot, plain, two, ["a"], [1]);
console.log(slot.value === undefined, plain.value === undefined, two.a === undefined, two.b);
