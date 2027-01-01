// Issue #1093: an instance of a generic class is one object with the interface it is seen as.
class Holder<V> {
  count = 1;
  value: V;
  constructor(value: V) { this.value = value; }
  bump(): number { this.count += 1; return this.count; }
}
class Named<V> extends Holder<V> {
  name = "named";
}
interface Loose { count: number | string }

const narrow = new Holder<number>(1);
const loose: Loose = narrow;
loose.count = 5;
console.log(narrow.count, loose.count, (loose as unknown) === narrow);
narrow.count = 7;
console.log(narrow.bump(), loose.count);

const sub = new Named<string>("a");
const looseSub: Loose = sub;
looseSub.count = 9;
console.log(sub.count, looseSub.count, sub.bump(), looseSub.count, (looseSub as unknown) === sub);

const text = new Holder<number>(1);
const looseText: Loose = text;
looseText.count = "free";
console.log(`${text.count}`, looseText.count, JSON.stringify(text));

// An object behind a wider instantiation, then seen as the interface.
const inner = new Holder<number>(3);
const wide: Holder<unknown> = inner;
const looseWide: Loose = wide;
looseWide.count = 12;
console.log(inner.count, wide.count, looseWide.count, (looseWide as unknown) === inner);
const subWide: Holder<unknown> = new Named<string>("b");
const looseSubWide: Loose = subWide;
looseSubWide.count = 20;
console.log(subWide.count, subWide.bump(), looseSubWide.count, JSON.stringify(looseSubWide));
