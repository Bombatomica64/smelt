// A wider type argument that is a union. No type of the program is `unknown`.
class Holder<V> {
  value: V;
  constructor(value: V) {
    this.value = value;
  }
  set(value: V): void {
    this.value = value;
  }
}
const holder = new Holder<number>(1);
const wide: Holder<number | string> = holder;
wide.value = "free";
console.log(holder.value, wide.value);
wide.set("more");
console.log(holder.value, wide.value);
holder.value = 3;
console.log(holder.value, wide.value);
const flag: Holder<number | boolean> = holder;
flag.value = true;
console.log(holder.value, String(wide.value));
