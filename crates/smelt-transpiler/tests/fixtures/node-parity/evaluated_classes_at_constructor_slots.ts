type Maker = new (...args: any[]) => { show(): string };
class A { static kind = "a"; constructor(public x: number = 0) {} show() { return "a" + this.x; } }
class P { constructor(public x: number = 0) {} show() { return "p" + this.x; } }
function make(n: number) { return class Made { static n = n; constructor(public x: number = 0) {} show() { return "m" + n + this.x; } }; }
const M = make(1), N = make(2);
class H extends M {}
let which: Maker = A;
function seen(v: any) { return [v === A, v === P, v === M, v === N, v === H].map(Number).join("") + " " + v.name; }
console.log("A", seen(which));
which = P; console.log("P", seen(which));
which = M; console.log("M", seen(which));
which = N; console.log("N", seen(which));
which = H; console.log("H", seen(which), new which(3).show());
const list: Maker[] = [A, P, M]; console.log(list.map(seen).join());

// A slot that says what the class takes.
type Typed = new (x?: number) => { show(): string };
let typed: Typed = A; console.log("A", seen(typed));
typed = P; console.log("P", seen(typed));
typed = M; console.log("M", seen(typed), new typed(4).show());
function take(C: Maker, D: Typed) { return seen(C) + seen(D) + (C === (D as any)); }
console.log(take(A, A)); console.log(take(P, P)); console.log(take(N, N));
const other: Typed = N;
console.log(typed === M, (other as any) === (M as any), typed === other, other.name);
function may(one?: Typed): string { return [one === M, M !== one, one == N].join(); }
console.log(may(M), may(N), may());
// What code without types constructs takes an object of the host too.
function kept(t: string) { return class Kept extends Blob { got: string; constructor(a: any[], b: string, o?: BlobPropertyBag) { super(a, o); this.got = t + a.length + b; } }; }
const held: any[] = [kept("z")];
console.log(new held[0](["abc"], "c").got);
