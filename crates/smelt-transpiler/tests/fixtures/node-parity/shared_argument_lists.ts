function spread<F extends (...args: any[]) => any>(func: F): (argsArr: Parameters<F>) => ReturnType<F> {
  return function (this: any, argsArr: Parameters<F>) {
    return func.apply(this, argsArr);
  };
}
const greet = (name: string, greeting: string = "Hello"): string => greeting + ", " + name;
console.log(spread(greet)(["Ada"]), spread(greet)(["Ada", "Hi"]));
const said = spread((a: number, b?: number) => a + (b ?? 10));
console.log(said([1]), said([1, 2]));
function later<F extends (...args: any[]) => any>(func: F): (given: Parameters<F>) => ReturnType<F> {
  return (given: Parameters<F>) => func(...given);
}
console.log(later(greet)(["Bea"]), later(greet)(["Bea", "Oi"]));
const counted = (...all: Array<string | undefined>): number => all.length;
function numbered<F extends (a: string, b?: string) => number>(func: F): (given: Parameters<F>) => number {
  return function (given: Parameters<F>) { return func.apply(null, given) + given.length; };
}
console.log(numbered(counted)(["a"]), numbered(counted)(["a", "b"]));
