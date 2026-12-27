// A list seen at another type of the same items is the same list, also where
// the runtime keeps both item types erased.
function described(own: PropertyDescriptor[]): number {
  const seen: TypedPropertyDescriptor<unknown>[] = own;
  seen.push({ value: 1 });
  return own.length;
}
function held(own: WeakKey[]): number {
  const seen = own as object[];
  seen.push({});
  return own.length;
}
const kept: PropertyDescriptor[] = [{ value: 2 }];
console.log(described([]), described(kept), kept.length, held([{}]));
