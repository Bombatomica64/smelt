function n(a?: number, b?: number): number {
  return arguments.length;
}
const xs: number[] = [];
const ys = [1, 2, 3];
console.log((n as (...a: number[]) => number)(...xs), (n as (...a: number[]) => number)(...ys));
export {};
