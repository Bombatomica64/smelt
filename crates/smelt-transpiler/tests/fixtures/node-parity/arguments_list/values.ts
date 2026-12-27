function isEmptyish(value: unknown): boolean {
  return Array.isArray(value) || value === undefined;
}
function kind(value: unknown): string {
  return Object.prototype.toString.call(value) + typeof value;
}
function empty(): boolean {
  return isEmptyish(arguments);
}
function nonEmpty(value: string, count: number): string {
  return kind(arguments);
}
const captureArgs = function (a: string, b: string): string {
  return kind(arguments) + isEmptyish(arguments);
};
console.log(empty(), nonEmpty("a", 1), captureArgs("a", "b"));
function keep(...xs: unknown[]): IArguments {
  return arguments;
}
console.log(kind(keep(1, 2)), keep(1, 2).length, Array.from(keep(3, 4)), JSON.stringify(keep(5)));
export {};
