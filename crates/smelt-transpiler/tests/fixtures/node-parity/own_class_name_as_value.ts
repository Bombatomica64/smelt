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
export {};
