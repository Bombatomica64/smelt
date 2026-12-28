// A generic class made by a function.
function store(initial: number) {
  class Store<U> { constructor(public value: U) {} both(): [number, U] { return [initial, this.value]; } }
  return Store;
}
const N = store(1), M = store(2);
const n = new N("a"), m = new M(true);
console.log(n.both(), m.both(), n instanceof N, (n as unknown) instanceof M, n.constructor === N, n.constructor === (M as unknown));
function build(C: new (value: string) => { value: string }) { return new C("built").value; }
console.log(build(N), build(M));
