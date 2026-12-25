// Stores that become part of the literal, in the order they run.
const log: string[] = [];
function note<T>(s: string, v: T): T { log.push(s); return v; }
class In { constructor(public out: Out, public n: number) { log.push("in"); } }
class Out { in1: In; x: number; y: string;
  constructor(n: number, up: boolean) {
    let k = n;
    this.x = note("x", k); k += 1;
    if (up) this.y = note("y1", "up"); else this.y = note("y2", "down");
    this.in1 = new In(this, k);
  }
}
const o = new Out(1, true); console.log(o.x, o.y, o.in1.n, o.in1.out === o, log.join());
class Leaf { constructor(public v: number) {} }
class Tree { left: Leaf; right: Leaf; sum: number;
  constructor(a: number) { for (let i = 0; i < 2; i++) a += i; this.left = new Leaf(a); this.right = new Leaf(a + 1); this.sum = this.left.v + this.right.v; }
}
const t = new Tree(1); console.log(t.left.v, t.right.v, t.sum);
class Once { l: Leaf; constructor(n: number) { if (n < 0) throw new RangeError("neg"); while (true) { this.l = new Leaf(n); if (n++ > 2) break; } } }
console.log(new Once(1).l.v); try { new Once(-1); } catch (e) { console.log(String(e)); }
class A { b!: B; }
class B { a!: A; }
const a = new A(); const b = new B(); a.b = b; b.a = a;
console.log(a.b.a === a);
let later: A;
function set(): void { later = a; }
set();
console.log(later!.b === b);
