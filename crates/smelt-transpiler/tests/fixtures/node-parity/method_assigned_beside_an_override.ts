class Holder<V> {
  value: V;
  constructor(value: V) { this.value = value; }
  set(value: V): string { this.value = value; return "plain"; }
}
class Loud<V> extends Holder<V> {
  set(value: V): string { return `loud ${super.set(value)}`; }
}
const show = (holder: Holder<unknown>): string => `${holder.value} ${typeof holder.value}`;

const loud = new Loud<number>(1);
const wide: Holder<unknown> = loud;
console.log(wide.set("free"), show(wide));
console.log(wide.set(4), loud.value);

// This object has a function of its own from here on; the others keep the method.
const seen: number[] = [];
loud.set = (value: number) => { seen.push(value); return `own ${value}`; };
console.log(wide.set(5), show(wide), seen.length);
console.log(loud.set(6), seen.join());

const other = new Loud<number>(2);
const otherWide: Holder<unknown> = other;
console.log(otherWide.set("text"), show(otherWide));

const plain = new Holder<number>(3);
const plainWide: Holder<unknown> = plain;
console.log(plainWide.set("text"), show(plainWide));

// Assigned through the wider name.
const third = new Loud<number>(7);
const thirdWide: Holder<unknown> = third;
thirdWide.set = (value: unknown) => `wide ${typeof value}`;
console.log(thirdWide.set("x"), third.set(8), third.value);
