// What a callback typed `any` answers is of the type parameter only by the word of
// the function that returns it: it stays what it is.
function withDefault<T>(value: T, replace?: (v: T) => any): T {
  const replaced = replace?.(value);
  if (replaced !== undefined) {
    return replaced;
  }
  return value;
}
function apply<T>(value: T, replace: (v: T) => any): T { return withDefault(value, replace); }
function keep<T>(value: T): T { return withDefault(value, undefined); }
const rec = { a: 1, b: 2 };
const out = apply(rec, (v: any) => {
  if (v.a === 1) {
    return null;
  }
});
const same = apply(rec, () => undefined);
const kept = keep(rec);
console.log(out, same, kept.a + kept.b);

/// What Node prints for [`UNCHECKED_RETURNS_TS`].
function direct<T>(value: T, replace: (v: T) => any): T { return replace(value); }
function held<T>(value: T, replace: (v: T) => any): T { const kept: T = replace(value); return kept; }
console.log(direct(rec, () => null), direct(rec, (v) => v), direct(1, () => "x"), direct("a", () => 2));
console.log(held(rec, () => null), held(3, () => null), held("s", (v) => v + "!"));
