// The arguments of a constructor bind as those of any call: rest parameters, spreads, defaults.
class R { n: number; all: number[]; constructor(...xs: number[]) { xs.push(1); this.n = xs.length; this.all = xs; } }
class W { n: number; constructor(xs: number[]) { xs.push(1); this.n = xs.length; } }
class Named { label: string; tags: string[]; constructor(label: string, sep?: string, ...tags: string[]) { this.label = label + (sep ?? "-"); this.tags = tags; } }
class Sub extends R { constructor(...xs: number[]) { super(...xs); xs.push(9); } }
class Mixed extends Named { constructor(...tags: string[]) { super("m", "+", "first", ...tags); } }
class Plain extends Named {}
class Deep extends Plain { extra = 1; }
class Pair { a: number; b: number; constructor(a: number, b: number) { this.a = a; this.b = b; } }
class Twin extends Pair { constructor(...both: [number, number]) { super(...both); } }
class Bag<T> { items: T[]; constructor(...items: T[]) { this.items = items; } static of<U>(...items: U[]): Bag<U> { return new Bag(...items); } copy(): Bag<T> { return new Bag(...this.items); } }
class Texts extends Bag<string> { constructor(...items: string[]) { super(...items, "end"); } }
const a = [1, 2];
console.log(new R(1, 2).n, new R().n, new R(...a).all, new R(0, ...a, 5).all, a);
console.log(new W(a).n, a, new W([5]).n);
console.log(new Named("x"), new Named("x", "y", "p", "q"), new Named("x", ...["s", "t", "u"]));
console.log(new Sub(...a).all, a, new Mixed("t").tags, new Plain("p", "q", "r").tags, new Deep("d", "e", ...["f"]).tags);
const two: [number, number] = [3, 4];
console.log(new Pair(...two), new Twin(5, 6));
console.log(Bag.of(1, 2).items, Bag.of("a").copy().items, new Bag<number | null>(1, null).items, new Texts("a").items);
const Anon = new (class { xs: number[]; constructor(...xs: number[]) { this.xs = xs; } })(1, ...a);
console.log(Anon.xs);
