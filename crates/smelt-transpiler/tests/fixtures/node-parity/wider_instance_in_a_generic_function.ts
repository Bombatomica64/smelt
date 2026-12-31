class Holder<V> {
  value: V;
  constructor(value: V) {
    this.value = value;
  }
}
function store<T>(holder: Holder<T>, value: T): void {
  holder.value = value;
}
function pass<T>(holder: Holder<T>, value: T): Holder<T> {
  store(holder, value);
  return holder;
}
const one = new Holder<number>(1);
store<unknown>(one, "free");
console.log(`${one.value}`);
store(one, 3);
console.log(one.value + 1);
const seen = pass<unknown>(one, "again");
console.log(String(one.value), String(seen.value), seen === one);
