/** A class is a value by its own name inside its bodies. */
interface S { v: number; build?(): S }
class K {
  static v = 1;
  static build(): S { return K; }
  static me() { return K; }
  static other(): number { return K.v; }
  static pack(): any { return { k: K }; }
  constructor(readonly n: number = 5) {}
  own(): S { return K; }
  like(x: unknown): boolean { return x === K; }
  static make(): any { const C: any = K; return new C(7); }
}
console.log(K.v, K.build() === (K as S), K.me() === K, K.other(), typeof K.pack().k, K.pack().k === K);
console.log(new K().own().v, new K().like(K), new K().like(1), K.make().n, K.make() instanceof K);
K.build().v = 3; console.log(K.v, K.other());
function read(s: S): number { return s.v; }
class L extends K { static v = 7; static both(): number { return read(L) + read(K); } }
console.log(L.both());
// A class expression's own name is the class inside it, and nothing outside.
const Box = class Inner {
  static n = 1;
  static self(): typeof Inner { return Inner; }
  static any(): any { return Inner; }
  static make(): number { const I: any = Inner; return new I().v; }
  v = 4;
  like(x: unknown): boolean { return x === Inner; }
};
console.log(Box.name, Box.any() === Box, Box.self().n, Box.make(), new Box().like(Box), Box.any().name);
class Inner { static n = 9; }
console.log(Inner.n, Box.self().n, (Box.any() as any) === Inner);
const Pair = class Two { static n = 1; make(): Two { return new Two(); } static twice(): number { return Two.n * 2; } name(): string { return Two.name; } };
console.log(new Pair().make() instanceof Pair, Pair.twice(), new Pair().name());
function classOf() { return class Made { static k = 2; static me(): any { return Made; } }; }
const A = classOf(), B = classOf(); console.log(A.me() === A, A.me() === B, B.me() === B);
export {};
