type Made = new (...args: any[]) => object;
function wide<T extends Made>(value: T) { return class extends value { wide = true; }; }

class Pair<A, B = string> {
  constructor(public first: A, public second: B) {}
  swap(): Pair<B, A> { return new Pair(this.second, this.first); }
}

// The class made is as generic as the one it extends.
const Wide = wide(Pair);
const one = new Wide(1, "a");
console.log(one.first, one.wide, one.swap().first);

const Twice = wide(wide(Pair));
class Sub extends Twice { sub = 1; }
function first<A>(pair: Pair<A, unknown>): A { return pair.first; }
const number: number = first(new Twice(1, "a"));
console.log(number + 1, new Sub("x", 2).second, new Sub("x", 2).wide);
console.log(new Twice(1, 2) instanceof Pair, new Sub("x", 1) instanceof Twice);

function local() {
  return class Kept<A, B> extends Pair<A, B> { kept = true; };
}
const Kept = local();
console.log(first(new Kept("k", 1)), new Kept(1, 2).kept);
