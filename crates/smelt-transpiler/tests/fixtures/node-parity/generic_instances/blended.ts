// Dynamic and typed uses of one function that calls itself at `any`.
function isPlain(v: unknown): v is Record<PropertyKey, any> { return typeof v === "object" && v !== null && !Array.isArray(v); }
function isBarred(k: PropertyKey): boolean { return k === "__proto__"; }
function blendWith<T extends Record<PropertyKey, any>, S extends Record<PropertyKey, any>>(
  target: T,
  source: S,
  merge: (targetValue: any, sourceValue: any, key: string, target: T, source: S) => any
): T & S {
  const names = Object.keys(source) as Array<keyof T>;

  for (let i = 0; i < names.length; i++) {
    const key = names[i];

    if (isBarred(key)) {
      continue;
    }

    const sourceValue = source[key];
    const targetValue = target[key];

    const merged = merge(targetValue, sourceValue, key as string, target, source);

    if (merged !== undefined) {
      target[key] = merged;
    } else if (Array.isArray(sourceValue)) {
      if (Array.isArray(targetValue)) {
        target[key] = blendWith<any, S[keyof T]>(targetValue, sourceValue, merge);
      } else {
        target[key] = blendWith<any, S[keyof T]>([], sourceValue, merge);
      }
    } else if (isPlain(sourceValue)) {
      if (isPlain(targetValue)) {
        target[key] = blendWith<any, S[keyof T]>(targetValue, sourceValue, merge);
      } else {
        target[key] = blendWith<any, S[keyof T]>({}, sourceValue, merge);
      }
    } else if (targetValue === undefined || sourceValue !== undefined) {
      target[key] = sourceValue;
    }
  }

  return target;
}
function clone<T>(v: T): T { return (Array.isArray(v) ? [...v] : typeof v === "object" && v !== null ? { ...v } : v) as T; }
function blended<T extends Record<PropertyKey, any>, S extends Record<PropertyKey, any>>(target: T, source: S): T & S {
  return blendWith(clone(target), source, function blendWithin(targetValue, sourceValue) {
    if (Array.isArray(sourceValue)) {
      if (Array.isArray(targetValue)) { return blendWith(clone(targetValue), sourceValue, blendWithin); }
      return blendWith([], sourceValue, blendWithin);
    } else if (isPlain(sourceValue)) {
      if (isPlain(targetValue)) { return blendWith(clone(targetValue), sourceValue, blendWithin); }
      return blendWith({}, sourceValue, blendWithin);
    }
  });
}
const a = blendWith({ a: 1, b: 2 }, { b: 3, c: 4 }, (t, s) => typeof t === "number" && typeof s === "number" ? t + s : undefined);
console.log(a, a.b);
console.log(blendWith({ a: [1], n: "x" }, { a: [2] }, (t, s) => Array.isArray(t) ? t.concat(s) : undefined));
console.log(blendWith({ d: { e: 1 } }, { d: { f: 2 } }, () => undefined));

const base = { a: 1, d: { e: [1, 2] } }; console.log(blended(base, { b: 2 }), blended(base, { d: { e: [9] } }), base);
console.log(blended({ n: "x" }, { m: true }));
