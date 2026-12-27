const e = function (a?: number): number {
  return arguments.length;
};
console.log(e(), e(undefined), e(1));
[1, 2].map(function () {
  console.log(arguments.length);
});
const later = (f: (x?: string) => number) => f() * 10 + f(undefined);
console.log(
  later(function (x) {
    return arguments.length;
  }),
  later((...a) => a.length),
  later(e as any),
);
export {};
