// A method and a generic function used as values write an object made at another type
// argument.
class Holder<V> {
  value: V;
  constructor(value: V) {
    this.value = value;
  }
  set(value: V): void {
    this.value = value;
  }
}
function store<T>(holder: Holder<T>, value: T): void {
  holder.value = value;
}
function apply(
  act: (holder: Holder<unknown>, value: unknown) => void,
  holder: Holder<unknown>,
): void {
  act(holder, "callback");
}

const aliased = new Holder<number>(1);
const act = store;
act<unknown>(aliased, "alias");
console.log(`${aliased.value}`);

const handed = new Holder<number>(2);
apply(store, handed);
console.log(`${handed.value}`);
