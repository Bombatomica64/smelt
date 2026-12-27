function n(a?: number, b?: number): number {
  return arguments.length;
}
console.log(n(), n(undefined), n(1), n(1, undefined), n(1, 2));
const m = n;
console.log(m(), m(undefined), m(1, undefined));
function call(f: (a?: number, b?: number) => number): string {
  return `${f()} ${f(undefined)} ${f(1, undefined)}`;
}
console.log(call(n), n.length, m.length);
console.log(
  n.call(null),
  n.call(null, undefined),
  n.apply(null, []),
  n.apply(null, [undefined]),
  n.bind(null, 1)(),
  n.bind(null, 1)(undefined),
);
export {};
