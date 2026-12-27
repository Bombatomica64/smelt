function a(x?: any, y: any = 5): string {
  return [
    arguments.length,
    x,
    y,
    arguments[0],
    arguments[1],
    Array.from(arguments).length,
    [...(arguments as any)].length,
    Array.prototype.slice.call(arguments, 1).length,
  ].join("|");
}
console.log(a(), a(undefined), a(1), a(1, undefined), (a as any)(1, 2, 3));
const b: any = a;
console.log(b(), b(undefined), b(1, 2, 3));
function fwd(): string {
  return (a as any).apply(null, arguments);
}
console.log((fwd as any)(), (fwd as any)(undefined), (fwd as any)(1, 2));
function loop(...z: any[]): number {
  let s = 0;
  for (let i = 0; i < arguments.length; i++) s += arguments[i] ?? 100;
  return s;
}
console.log(loop(), loop(1, undefined), loop(1, 2, 3));
function t(a?: string, b?: string): string {
  switch (arguments.length) {
    case 0:
      return "none";
    case 1:
      return "one " + a;
    default:
      return "two " + b;
  }
}
console.log(t(), t(undefined), t("a", undefined));
const ts = [t];
console.log(ts[0](), ts[0](undefined));
const outer = function (q?: number) {
  const arrow = () => arguments.length;
  return arrow();
};
console.log(outer(), outer(undefined));
export {};
