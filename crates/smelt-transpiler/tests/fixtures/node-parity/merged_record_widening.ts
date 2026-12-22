// A literal a callee merges declared keys of other types into is typed for
// both: each field holds what it declares and what the merge writes.

function isPlainObject(value: unknown): value is Record<PropertyKey, any> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isMergeable(value: unknown): boolean {
  return isPlainObject(value) || Array.isArray(value);
}

// es-toolkit's `merge`: a mergeable source value merges into a mergeable
// target value in place (an array's indices into an object too).
function merge<T extends Record<PropertyKey, any>, S extends Record<PropertyKey, any>>(
  target: T,
  source: S,
): T & S {
  const keys = Object.keys(source) as Array<keyof S>;
  for (let i = 0; i < keys.length; i++) {
    const key = keys[i];
    const from = source[key];
    const into = (target as any)[key];
    if (isMergeable(from) && isMergeable(into)) {
      (target as any)[key] = merge(into, from);
    } else if (Array.isArray(from)) {
      (target as any)[key] = merge([] as any, from as any);
    } else if (isPlainObject(from)) {
      (target as any)[key] = merge({}, from);
    } else if (into === undefined || from !== undefined) {
      (target as any)[key] = from;
    }
  }
  return target as T & S;
}

function run(): void {
  // A null field merged with an array.
  const target1 = { a: null };
  const result1 = merge(target1, { a: [1, 2, 3] });
  console.log(result1 === target1, target1, JSON.stringify(target1));

  // An empty object an array is merged into, and a new key.
  const numbers = [1, 2, 3];
  const target2 = { a: 1, b: {} };
  const result2 = merge(target2, { b: numbers, c: 4 });
  console.log(target2, result2.a + 1, Object.keys(target2));

  // Nested objects of other shapes, merged in place.
  const target3 = { a: { b: { c: [1] } } };
  const result3 = merge(target3, { a: { b: { c: [2], d: 3 }, e: [4] } });
  console.log(JSON.stringify(result3), target3.a.b.c.length);

  // A source holding undefined: the merge keeps the declared value.
  const target4 = { a: 1, b: 2 };
  merge(target4, { b: undefined, c: 3 });
  console.log(target4, target4.a + target4.b);

  // A shallow merge replacing a string with a number.
  const target5 = { label: "x", n: 1 };
  Object.assign(target5, { label: 5 });
  console.log(target5, JSON.stringify(target5), target5.n + 1);
  // TypeScript still declares `label: string`: each read sees the number.
  console.log(typeof target5.label);
  const label: string | number = target5.label;
  if (typeof label === "string") {
    console.log("string", label.length);
  } else {
    console.log("number", label + 1);
  }
  console.log(target1.a === null, Array.isArray(target1.a));

  // A mixed literal whose number field becomes a string.
  const target6 = { id: 1, name: "n" };
  merge(target6, { id: "one" });
  console.log(target6, JSON.stringify(target6));
}

run();
