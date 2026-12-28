// C: a callback or a value, and a callback with a default.
interface Crate { tag: string; load: number }
const isCallable = (value: any): value is Function => !!(value && value.constructor && value.call && value.apply);
const isRow = Array.isArray;
function pairUp<K extends string | number | symbol, V>(keys: K[], values: V | ((key: K, at: number) => V) | V[]): Record<K, V> {
  if (!keys || !keys.length) return {} as Record<K, V>;
  const pick = isCallable(values) ? values : isRow(values) ? (_k: K, i: number) => values[i] : (_k: K, _i: number) => values;
  return keys.reduce((acc, key, at) => { acc[key] = pick(key, at); return acc; }, {} as Record<K, V>);
}
const indexBy = <T, Key extends string | number | symbol, Value = T>(rows: readonly T[], keyOf: (row: T) => Key, valueOf: (row: T) => Value = row => row as unknown as Value): Record<Key, Value> => {
  return rows.reduce((acc, row) => { acc[keyOf(row)] = valueOf(row); return acc; }, {} as Record<Key, Value>);
};
const shared: Crate = { tag: "s", load: 1 };
const byList = pairUp(["a", "b"], [1, 2]);
const byCall = pairUp(["a", "b"], (key, at) => key + at);
const byValue = pairUp(["x", "y"], shared);
byValue.x.load += 10;
console.log(byList.a + byList.b, byCall.b.toUpperCase(), byValue.y.load, shared.load);
console.log(Object.keys(pairUp([] as string[], 3)).length);
const crates: Crate[] = [{ tag: "p", load: 3 }, { tag: "q", load: 4 }];
const whole = indexBy(crates, (c) => c.tag);
const loads = indexBy(crates, (c) => c.tag, (c) => c.load);
whole.p.load = 30;
console.log(crates[0].load, loads.q + 1, Object.keys(whole).join());
