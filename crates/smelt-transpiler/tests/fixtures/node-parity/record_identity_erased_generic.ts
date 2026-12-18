// A string-keyed record handed to a generic body that is lifted to a Rust
// generic, and that erases its own `T` there, stays one object: the erased
// handle reads what the record's holder writes later, the record reads what
// is written through the erased handle, and the two are `===`.

// Erases `T` into an `unknown[]` slot (remeda's `constant(obj)` identity
// case: the record is written after the generic body erased it).
function stash<T>(value: T, into: unknown[]): T {
  into.push(value);
  return value;
}

// Erases `T` and writes through the erased handle (the reverse direction).
function assignInto<T extends object>(target: T, extra: object): T {
  Object.assign(target, extra);
  return target;
}

const bag: unknown[] = [];
const flags: Record<string, boolean> = {};
const same = stash(flags, bag);
console.log(JSON.stringify(bag[0]), bag[0] === flags, same === flags);
flags.a = true;
console.log(JSON.stringify(bag[0]), bag[0] === flags);

const scores: Record<string, number> = { x: 1 };
stash(scores, bag);
scores.y = 2;
console.log(JSON.stringify(bag[1]));

assignInto(scores, { z: 3 });
console.log(JSON.stringify(scores), scores.z);
