// `null` and `undefined` are two values. A statement-body callback returning
// both, and an array literal holding both, keep which one each value is, as
// the annotated `null | undefined` does (es-toolkit's `mergeWith` customizer,
// `uniq([null, undefined])`).
function merge(values: any[], customizer: (value: any) => any): string[] {
  return values.map(value => {
    const merged = customizer(value);
    return merged === undefined ? 'merge' : merged === null ? 'null' : String(merged);
  });
}
console.log(merge([null, 1, 'x'], value => {
  if (value === null) {
    return null;
  }
  return undefined;
}).join(' '));
const onlyNull = () => {
  return null;
};
console.log(onlyNull() === null, onlyNull() === undefined);
function uniq<T>(items: readonly T[]): T[] {
  return Array.from(new Set(items));
}
const mixed = [null, undefined, null, undefined];
console.log(uniq(mixed).length, JSON.stringify(uniq(mixed)), mixed.map(item => String(item)).join(' '));
console.log(uniq([null, undefined, null]).map(item => String(item)).join(' '));
