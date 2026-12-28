const e = function (): number {
  return arguments.length;
} as (...a: any[]) => number;
console.log(e(), e(undefined), e(1, 2));
const outer = function (q?: number) {
  const arrow = () => arguments.length;
  return arrow();
};
console.log(outer(), outer(undefined));
class C {
  m(): number {
    return arguments.length;
  }
}
console.log((new C() as any).m(1, 2));
export {};
