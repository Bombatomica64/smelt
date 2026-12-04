// `?.` calls: the receiver (or, for `?.()`, the callee) is tested once; a
// nullish one makes the whole call `undefined` without evaluating the
// arguments, and a present one is the call on that same receiver.

let evaluated = 0;
function arg(): number {
  evaluated += 1;
  return evaluated;
}

// A record receiver is never nullish: `?.toString()` is
// `Object.prototype.toString` on it, as `.toString()` is.
console.log(({ a: 1 })?.toString(), ({ a: 1 }).toString?.());
console.log(String(({ b: "x" })?.valueOf() === undefined));
const maybe: { a: number } | undefined = evaluated > 10 ? { a: 1 } : undefined;
const present: { a: number } | undefined = evaluated < 10 ? { a: 1 } : undefined;
console.log(maybe?.toString(), present?.toString());

// Erased receivers of every kind.
function show(value: any): string {
  return String(value?.toString());
}
console.log(show({ a: 1 }), show([1, 2]), show(42), show("s"), show(true));
console.log(show(null), show(undefined));
console.log(show(() => 1).length > 0);

// Erased methods and erased callees.
const obj: any = { m(x: number) { return "m" + x; }, n: null };
console.log(obj?.m(arg()), obj.missing?.(arg()), obj?.missing?.(arg()), obj.n?.(arg()));
const none: any = undefined;
const nil: any = null;
console.log(none?.m(arg()), nil?.m(arg()), none?.missing?.(arg()));
const fn: any = (x: number) => x * 2;
console.log(fn?.(arg()), nil?.(arg()), none?.(arg()));
console.log("arguments evaluated:", evaluated);

// Erased arrays, functions and primitives through `?.`.
const list: any = [3, 4];
console.log(list?.join("-"), list?.map((x: number) => x + 1).join(","), list?.length);
const named: any = function named() { return 1; };
console.log(named?.call(null), typeof named?.call);
const num: any = 5;
console.log(num?.toFixed(2), num?.toString(2));

// Typed optional callables.
const typedFn: ((x: number) => number) | undefined = evaluated > 0 ? (x: number) => x + 1 : undefined;
const absentFn: ((x: number) => number) | undefined = evaluated < 0 ? (x: number) => x + 1 : undefined;
console.log(typedFn?.(1), absentFn?.(arg()));
console.log("arguments evaluated:", evaluated);
