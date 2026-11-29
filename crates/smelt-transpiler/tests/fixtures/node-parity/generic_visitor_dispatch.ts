// A generic method `accept<R>(v: Visitor<R>): R` declared abstract on a base
// class and overridden on each subclass dispatches to the override with the
// visitor itself. The forward round-tripped the visitor through the erased
// boundary, where its methods were lost, and panicked ("value is not a
// function").
interface Visitor<R> {
  visitNum(n: Num): R;
  visitAdd(a: Add): R;
  visitMul(m: Mul): R;
}
abstract class Expr {
  abstract accept<R>(v: Visitor<R>): R;
}
class Num extends Expr {
  constructor(readonly value: number) {
    super();
  }
  accept<R>(v: Visitor<R>): R {
    return v.visitNum(this);
  }
}
class Add extends Expr {
  constructor(readonly l: Expr, readonly r: Expr) {
    super();
  }
  accept<R>(v: Visitor<R>): R {
    return v.visitAdd(this);
  }
}
class Mul extends Expr {
  constructor(readonly l: Expr, readonly r: Expr) {
    super();
  }
  accept<R>(v: Visitor<R>): R {
    return v.visitMul(this);
  }
}
class Evaluator implements Visitor<number> {
  visitNum(n: Num): number {
    return n.value;
  }
  visitAdd(a: Add): number {
    return a.l.accept(this) + a.r.accept(this);
  }
  visitMul(m: Mul): number {
    return m.l.accept(this) * m.r.accept(this);
  }
}
class Printer implements Visitor<string> {
  visitNum(n: Num): string {
    return String(n.value);
  }
  visitAdd(a: Add): string {
    return `(${a.l.accept(this)} + ${a.r.accept(this)})`;
  }
  visitMul(m: Mul): string {
    return `${m.l.accept(this)} * ${m.r.accept(this)}`;
  }
}
class Counter implements Visitor<number> {
  visitNum(): number {
    return 1;
  }
  visitAdd(a: Add): number {
    return a.l.accept(this) + a.r.accept(this);
  }
  visitMul(m: Mul): number {
    return m.l.accept(this) + m.r.accept(this);
  }
}
function main(): void {
  const e: Expr = new Mul(new Add(new Num(2), new Num(3)), new Num(4));
  console.log(e.accept(new Printer()), "=", e.accept(new Evaluator()));
  console.log(e.accept(new Counter()));
  const leaf: Expr = new Num(7);
  console.log(leaf.accept(new Printer()), leaf.accept(new Evaluator()) + 1);
}

main();
