// A class that extends what one copy makes is given to the next.
type Made = new (...args: any[]) => object;
function wide<T extends Made>(value: T) { return class extends value { wide = true; }; }
class Own { size = 1; }
const Box = wide(Own);
class Own2 extends Box { sub = 1; }
const Sub = wide(Own2);
console.log(new Sub().size, new Sub().wide);
class Own3 extends Sub { last = this.sub + this.size; }
const Last = wide(Own3);
console.log(new Last().last, new Last() instanceof Box, new Sub() instanceof Last);
