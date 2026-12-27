function r(a: number, ...rest: (number | undefined)[]): string {
  return `${a}|${rest.length}|${rest.map((x) => String(x)).join(",")}`;
}
console.log(r(1));
console.log(r(1, undefined));
console.log(r(1, 2, undefined));
const xs: number[] = [4, 5, 6];
console.log(r(1, ...xs));
console.log(r(1, ...xs, undefined));
console.log(r(1, ...[]));
const s = r;
console.log(s(9), s(9, undefined), s.length);
console.log(
  r.call(null, 1),
  r.call(null, 1, undefined),
  r.apply(null, [1, 2, 3]),
  r.apply(null, [1]),
);
const b = r.bind(null, 5);
console.log(b(), b(undefined), b.length);
export {};
