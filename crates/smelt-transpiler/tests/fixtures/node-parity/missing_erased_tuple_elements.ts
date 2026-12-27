// A position that takes any value may be missing, wherever it is read.
function pick(...args: [key?: unknown | string, pattern?: unknown]): unknown {
  return args.length === 2 ? args[1] : args[0];
}
function loose(...args: [key?: any | number, other?: any]): string {
  const value = args[0];
  return `${args.length} ${typeof value} ${value === undefined}`;
}
function unpacked(...args: [key?: unknown | string, other?: string]): unknown[] {
  const [key, other = "none"] = args;
  return [args.length, key, other];
}
function required(...args: [key: unknown | string, other?: string]): unknown[] {
  return [args.length, args[0], args[0] === undefined];
}
function handed(...args: [key?: unknown | string]): unknown {
  const seen = (value: unknown) => [value === undefined, value === null];
  return [args.length, ...seen(args[0])];
}
function both(...args: [first?: unknown | string, second?: number]): string {
  const total = (args[1] ?? 0) + args.length;
  return `${String(args[0])} ${total}`;
}
console.log(pick(), pick("a"), pick(1, 2), pick(null), pick("a", undefined));
console.log(loose(), loose(undefined), loose(4), loose(null, 1));
console.log(unpacked(), unpacked("k"), unpacked(1, "two"), unpacked(undefined, "x"));
console.log(required("k"));
console.log(handed(), handed(undefined), handed(null), handed("x"));
console.log(both(), both("a"), both({}, 4));
