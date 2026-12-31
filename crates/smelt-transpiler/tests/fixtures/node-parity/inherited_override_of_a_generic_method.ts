// A subclass of a subclass inherits an override of a method that takes a type parameter.
class Holder<V> {
  value: V;
  constructor(value: V) {
    this.value = value;
  }
  set(value: V): V {
    this.value = value;
    return value;
  }
}
class Loud<A> extends Holder<A> {
  last: A[] = [];
  set(value: A): A {
    this.last.push(value);
    return super.set(value);
  }
}
class Louder<B> extends Loud<B> {
  name = "louder";
}
function fill(holder: Holder<number>, value: number): number {
  return holder.set(value) + 1;
}
const louder = new Louder<number>(1);
console.log(fill(louder, 2), louder.value, louder.last.join(), louder.name);
console.log(fill(new Holder<number>(1), 3));
