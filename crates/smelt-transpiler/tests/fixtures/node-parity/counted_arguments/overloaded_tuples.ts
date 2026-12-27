function ov(a: string): string;
function ov(a: string, b: number | undefined): string;
function ov(...a: [string, (number | undefined)?]): string {
  return `${a.length}:${a[1]}`;
}
console.log(ov("a"), ov("a", undefined), ov("a", 1));
const o2 = ov;
console.log(o2("a"), o2("a", undefined));
export {};
