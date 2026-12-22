// `typeof` on a value whose static type is a mapped type over a type parameter
// (`Partial<T>`, `Readonly<T>`). TypeScript narrows such a value to `never`
// under every kind but `"object"`, yet at run time it holds whatever `T` was
// instantiated with: `Partial<number>` is `number`, and `Partial<F>` of a
// function type `F` is that function. Every kind below reaches the mapped
// value through valid source, so the run-time test must still see it.

// The kind of a lone mapped value.
function kindOf<T>(value: Partial<T>): string {
  return typeof value === "function" ? "fn" : typeof value;
}
function frozenKind<T>(value: Readonly<T>): string {
  switch (typeof value) {
    case "number":
      return "number " + String(value);
    case "string":
      return "string " + String(value);
    case "object":
      return Array.isArray(value) ? "array" : "object";
    default:
      return typeof value;
  }
}
console.log(kindOf(() => 1), kindOf(5), kindOf("s"), kindOf({ a: 1 }), kindOf([1]), kindOf(true));
console.log(frozenKind(7), frozenKind("x"), frozenKind([1, 2]), frozenKind({ b: 2 }), frozenKind(false));

// A `switch` whose `"function"` case only the mapped arm can take.
function caseOf<T>(value: Partial<T> | string): string {
  switch (typeof value) {
    case "function":
      return "fn";
    case "string":
      return "string " + value;
    default:
      return typeof value;
  }
}
console.log(caseOf(() => 1), caseOf("s"), caseOf(4), caseOf({ c: 1 }));

// es-toolkit's `dropRightWhile` predicate: a callback, a `Partial<T>` to
// match, a `[key, value]` pair, or a property key. Each `typeof` branch
// narrows the union; a `Partial<T>` that holds a function, a number or a
// string at run time takes that kind's branch.
type Predicate<T> = ((item: T, index: number, arr: readonly T[]) => unknown) | Partial<T> | [keyof T, unknown] | PropertyKey;

function dropRightWhileLike<T>(arr: readonly T[], predicate: Predicate<T>): T[] {
  switch (typeof predicate) {
    case "function": {
      let end = arr.length;
      while (end > 0 && predicate(arr[end - 1], end - 1, arr)) end -= 1;
      return arr.slice(0, end);
    }
    case "object": {
      if (Array.isArray(predicate) && predicate.length === 2) {
        const [key, value] = predicate;
        let end = arr.length;
        while (end > 0 && (arr[end - 1] as any)[key] === value) end -= 1;
        return arr.slice(0, end);
      }
      const pattern = predicate as object;
      let end = arr.length;
      while (end > 0 && Object.entries(pattern).every(([key, value]) => (arr[end - 1] as any)[key] === value)) end -= 1;
      return arr.slice(0, end);
    }
    case "symbol":
    case "number":
    case "string": {
      let end = arr.length;
      while (end > 0 && (arr[end - 1] as any)[predicate]) end -= 1;
      return arr.slice(0, end);
    }
  }
  return arr.slice();
}

type User = { name: string; active: boolean };
const users: User[] = [
  { name: "a", active: true },
  { name: "b", active: false },
  { name: "c", active: false },
];
console.log(JSON.stringify(dropRightWhileLike(users, (user) => !user.active)));
console.log(JSON.stringify(dropRightWhileLike(users, { active: false })));
console.log(JSON.stringify(dropRightWhileLike(users, ["active", false])));
console.log(JSON.stringify(dropRightWhileLike(users, "name")));

// `Partial<T>` instantiated with primitives and a function type: the mapped
// arm holds a number, a string or a function at run time.
const flags = [0, 1, 1];
console.log(JSON.stringify(dropRightWhileLike(flags, 1)));
console.log(JSON.stringify(dropRightWhileLike(["x", "", "y"], "length")));
const isOdd = (n: number) => n % 2 === 1;
const callbacks: ((n: number) => boolean)[] = [isOdd, isOdd];
console.log(dropRightWhileLike<(n: number) => boolean>(callbacks, isOdd).length);

// The function value handed on through a generic caller whose own static type
// for it is only `Partial<T>`.
function pickBranch<T>(items: readonly T[], predicate: ((item: T) => unknown) | Partial<T>): string {
  if (typeof predicate === "function") {
    return "fn-branch:" + items.filter((item) => predicate(item)).length;
  }
  return "object-branch:" + Object.keys(predicate as object).length;
}
function forward<T>(items: readonly T[], predicate: Partial<T>): string {
  return pickBranch(items, predicate);
}
const always = (_: unknown) => true;
console.log(pickBranch([always], always), forward([always], always), forward([{ k: 1 }], { k: 1 }));

// A class's own type parameter: the method reads a `Partial<T>` arm's kind
// from the value the arm holds.
class Holder<T> {
  constructor(public value: T) {}
  kindOf(probe: Partial<T> | string): string {
    return typeof probe;
  }
  isList(probe: Partial<T> | number): boolean {
    return Array.isArray(probe);
  }
}
const numbers = new Holder(1);
const records = new Holder({ a: 1 });
const lists = new Holder([1, 2]);
console.log(numbers.kindOf(2), numbers.kindOf("s"), records.kindOf({ a: 2 }), lists.kindOf([3]));
console.log(lists.isList([3]), lists.isList(3), records.isList({ a: 3 }));
