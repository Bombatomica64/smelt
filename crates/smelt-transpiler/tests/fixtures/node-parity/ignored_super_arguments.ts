// A base ignores the arguments it has no parameter for.
type Made = new (...args: any[]) => object;
const log: string[] = [];
function noted(text: string): string { log.push(text); return text; }
function plain<T extends Made>(Base: T) {
  return class extends Base { constructor(...args: any[]) { super(...args); } };
}
class Point { constructor(public x: number, public y: string = "z") {} }
class Empty { q = 1; }
const MadePoint = plain(Point);
const MadeEmpty = plain(Empty);
console.log(new MadePoint(1).x, new MadePoint(1, "q").y, new MadePoint(1).y, new (MadeEmpty as Made as new (...args: any[]) => Empty)(1, 2).q);

class Direct extends Empty {
  constructor(...args: string[]) { super(...([noted("ran"), ...args] as unknown as [])); }
}
console.log(new Direct("a").q, log.join());
