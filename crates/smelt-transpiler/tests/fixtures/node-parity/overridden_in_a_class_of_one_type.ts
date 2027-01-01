class Holder<T> {
  value: T;
  constructor(value: T) { this.value = value; }
  set(value: T): void { this.value = value; }
  swap(value: T): T { const old = this.value; this.value = value; return old; }
}
class Count extends Holder<number> {
  writes: number = 0;
  set(value: number): void { this.writes += 1; this.value = value; }
  swap(value: number): number { this.writes += 10; return super.swap(value + 1); }
}
// Inherits both overrides.
class Named extends Count {
  name: string = "named";
}
class Shout extends Holder<string> {
  set(value: string): void { this.value = value.toUpperCase(); }
}
// The same class of any type: its view is another one.
class Loud<T> extends Holder<T> {
  set(value: T): void { console.log("loud"); this.value = value; }
}
function put(holder: Holder<unknown>, value: unknown): void { holder.set(value); }
function swap(holder: Holder<unknown>, value: unknown): unknown { return holder.swap(value); }

const count = new Count(1);
put(count, 5);
console.log(count.value, count.writes);
console.log(swap(count, 7), count.value, count.writes);

const named = new Named(2);
put(named, 6);
console.log(swap(named, 8), named.value, named.writes, named.name);

const shout = new Shout("a");
put(shout, "text");
console.log(shout.value, JSON.stringify(shout));

const loud = new Loud<number>(1);
put(loud, "free");
console.log(`${(loud as Holder<unknown>).value} ${JSON.stringify(loud)}`);

const plain = new Holder<number>(1);
put(plain, "free");
console.log(`${(plain as Holder<unknown>).value} ${JSON.stringify(plain)}`);

// Several classes behind one name.
const all: Holder<unknown>[] = [new Count(3), new Shout("b"), new Loud<number>(4)];
for (const one of all) {
  one.set(one instanceof Shout ? "each" : 9);
  console.log(one.value, one instanceof Count);
}
