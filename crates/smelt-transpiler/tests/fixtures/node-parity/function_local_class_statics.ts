// Each evaluation of a class declaration creates a new class with fresh
// statics: a class declared in a function body gets its own static fields,
// static blocks and identity per call.
function make(n: number): number {
  class Counter {
    static count = 0;
    static bump(by: number): number { Counter.count += by; return Counter.count; }
  }
  return Counter.bump(n);
}
console.log(make(3), make(2));

// A closure keeps the class of its own evaluation.
function tagger(): () => number {
  class T { static seen = 0; }
  return () => ++T.seen;
}
const t1 = tagger();
const t2 = tagger();
console.log(t1(), t1(), t2());

// A static block runs once per evaluation and reads the function's locals.
const log: string[] = [];
function withBlock(tag: string): number {
  class B {
    static runs = 0;
    static {
      B.runs += 1;
      log.push(`block ${tag}`);
    }
  }
  return B.runs;
}
console.log(withBlock("a"), withBlock("b"), log.join(";"));

// A static initialized from an enclosing local.
function based(n: number): number {
  class Base { static base = n; static add(k: number): number { Base.base += k; return Base.base; } }
  return Base.add(1);
}
console.log(based(10), based(20));

// Instances of two evaluations belong to their own evaluation's class.
function kind(): { make: () => object; is: (x: object) => boolean; made: () => number } {
  class K { static made = 0; constructor() { K.made++; } }
  return { make: () => new K(), is: (x: object) => x instanceof K, made: () => K.made };
}
const k1 = kind();
const k2 = kind();
const a = k1.make();
k1.make();
const b = k2.make();
console.log(k1.is(a), k1.is(b), k2.is(b), k2.is(a), k1.made(), k2.made());

// A class expression in a loop body is a new class every iteration.
function loops(): string {
  const totals: number[] = [];
  for (let i = 0; i < 3; i++) {
    const C = class { static hits = 0; static hit(): number { C.hits += 1; return C.hits; } };
    C.hit();
    totals.push(C.hit());
  }
  for (let i = 0; i < 2; i++) {
    class D { static n = 0; }
    D.n++;
    totals.push(D.n);
  }
  return totals.join(",");
}
console.log(loops());

// Near-misses: a module-level class keeps one set of statics; a local class
// without static state needs none.
class Top { static count = 0; static bump(): number { Top.count++; return Top.count; } }
function useTop(): number { return Top.bump(); }
console.log(useTop(), useTop());
function noStatic(n: number): number {
  class P { constructor(public v: number) {} static twice(x: number): number { return x * 2; } }
  return P.twice(new P(n).v);
}
console.log(noStatic(2), noStatic(5));

// A base class a call returns is made per call, with statics of its own: the
// subclass reads the evaluation it extends.
function countedBase() {
  class Counted {
    static made = 0;
    static make(): number {
      Counted.made += 1;
      return Counted.made;
    }
  }
  return Counted;
}
class Tree extends countedBase() {}
Tree.make();
console.log(Tree.make(), Tree.made, countedBase().made);
