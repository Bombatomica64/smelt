interface Holder<T> { v?: T | null }

function describe(holder: Holder<number | null>): string {
  if (holder.v === undefined) return "missing";
  if (holder.v === null) return "null";
  return "number " + (holder.v + 1);
}

function held<T>(holder: Holder<T>): string {
  if (holder.v === undefined) return "missing";
  if (holder.v === null) return "null";
  return "value";
}

const a: Holder<number | null> = { v: null };
const b: Holder<number | null> = {};
const c: Holder<number | null> = { v: 4 };
const d: Holder<number | null> = { v: undefined };

for (const holder of [a, b, c, d]) {
  console.log(describe(holder), held(holder), holder.v ?? 9, holder.v == null);
}

a.v = 7;
console.log(describe(a), held(a), a.v ?? 9);
a.v = undefined;
console.log(describe(a), held(a), a.v ?? 9);
a.v = null;
console.log(describe(a), held(a), a.v ?? 9);

const plain: Holder<number> = { v: null };
console.log(held(plain), plain.v === null, plain.v === undefined);
