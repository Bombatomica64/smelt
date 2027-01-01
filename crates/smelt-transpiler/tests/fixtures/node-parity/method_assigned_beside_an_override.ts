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

// The method of another class, and of a class above or below, is no method of this object's.
class Quiet<V> extends Holder<V> {
  name = "quiet";
}
class Logger {
  set(value: unknown): string { return `logger ${value === undefined}`; }
}

const a = new Holder<number>(1);
const aWide: Holder<unknown> = a;
console.log(aWide.set("free"), show(aWide));
a.set = new Logger().set;
console.log(aWide.set("text"), show(aWide), a.set(4));

const b = new Holder<number>(1);
const bWide: Holder<unknown> = b;
b.set = Logger.prototype.set;
console.log(bWide.set("text"), show(bWide), b.set(4));

// The method of the base class in an instance of one that overrides it.
const sub = new Loud<number>(1);
const subWide: Holder<unknown> = sub;
console.log(subWide.set("free"), show(subWide));
const subBase = new Holder<number>(0);
const subTaken = subBase.set;
sub.set = subTaken;
console.log(subWide.set(5), show(subWide));

// The method of another instance of the class, and of one that inherits it.
const c = new Loud<number>(1);
const d = new Loud<number>(2);
const cWide: Holder<unknown> = c;
c.set = d.set;
console.log(cWide.set("text"), show(cWide), show(d));
const q = new Quiet<number>(1);
const qWide: Holder<unknown> = q;
console.log(qWide.set("free"), show(qWide));
const qBase = new Holder<number>(0);
const qTaken = qBase.set;
q.set = qTaken;
console.log(qWide.set("text"), show(qWide));
