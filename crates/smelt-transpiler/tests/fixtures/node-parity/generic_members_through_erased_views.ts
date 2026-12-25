class SomeSetter<T> {
  seen = 0;
  constructor(public value: T) {}
  get only(): T { return this.value; }
  set only(value: T) { this.seen += 1; this.value = value; }
}
const builtSetter = new SomeSetter<number | string>(12);
const erased_wideSetter: any = builtSetter;
const wideSetter: SomeSetter<unknown> = erased_wideSetter;
const erased_seenSetter: any = builtSetter;
const seenSetter: SomeSetter<number> = erased_seenSetter;
seenSetter.only = 14; console.log(builtSetter.value, builtSetter.seen, seenSetter.only);
builtSetter.only = 3; console.log(seenSetter.value, wideSetter.only);
class SomeOptmethod<T> {
  seen = 0;
  constructor(public value: T) {}
  join?(value: T): string { this.seen += 1; return `${this.value}${value}`; }
}
const builtOptmethod = new SomeOptmethod<number | string>(12);
const erased_wideOptmethod: any = builtOptmethod;
const wideOptmethod: SomeOptmethod<unknown> = erased_wideOptmethod;
const erased_seenOptmethod: any = builtOptmethod;
const seenOptmethod: SomeOptmethod<number> = erased_seenOptmethod;
console.log(seenOptmethod.join?.(5), builtOptmethod.seen, wideOptmethod.join?.(6));
class SomeOptparam<T> {
  seen = 0;
  constructor(public value: T) {}
  show: (value: T, more?: T) => string = (value, more) => `${value} ${more}`;
}
const builtOptparam = new SomeOptparam<number | string>(12);
const erased_wideOptparam: any = builtOptparam;
const wideOptparam: SomeOptparam<unknown> = erased_wideOptparam;
const erased_seenOptparam: any = builtOptparam;
const seenOptparam: SomeOptparam<number> = erased_seenOptparam;
console.log(seenOptparam.show(1), seenOptparam.show(1, 2));
class SomeGeneric<T> {
  seen = 0;
  constructor(public value: T) {}
  map<U>(change: (value: T) => U): SomeGeneric<U> { this.seen += 1; return new SomeGeneric(change(this.value)); }
}
const builtGeneric = new SomeGeneric<number | string>(12);
const erased_wideGeneric: any = builtGeneric;
const wideGeneric: SomeGeneric<unknown> = erased_wideGeneric;
const erased_seenGeneric: any = builtGeneric;
const seenGeneric: SomeGeneric<number> = erased_seenGeneric;
console.log(seenGeneric.map((value) => value + 1).value, builtGeneric.seen, builtGeneric.map((value) => `${value}!`).value);
class SomeReturnsfn<T> {
  seen = 0;
  constructor(public value: T) {}
  maker(): (value: T) => string { return (value) => `${this.value} ${value}`; }
}
const builtReturnsfn = new SomeReturnsfn<number | string>(12);
const erased_wideReturnsfn: any = builtReturnsfn;
const wideReturnsfn: SomeReturnsfn<unknown> = erased_wideReturnsfn;
const erased_seenReturnsfn: any = builtReturnsfn;
const seenReturnsfn: SomeReturnsfn<number> = erased_seenReturnsfn;
console.log(seenReturnsfn.maker()(1), wideReturnsfn.maker()(2));
class SomeRestfn<T> {
  seen = 0;
  constructor(public value: T) {}
  rest: (...values: T[]) => number = (...values) => values.length;
}
const builtRestfn = new SomeRestfn<number | string>(12);
const erased_wideRestfn: any = builtRestfn;
const wideRestfn: SomeRestfn<unknown> = erased_wideRestfn;
const erased_seenRestfn: any = builtRestfn;
const seenRestfn: SomeRestfn<number> = erased_seenRestfn;
console.log(seenRestfn.rest(1, 2), wideRestfn.rest(1));
builtRestfn.rest = (...values) => values.length * 2; console.log(seenRestfn.rest(1, 2, 3));
