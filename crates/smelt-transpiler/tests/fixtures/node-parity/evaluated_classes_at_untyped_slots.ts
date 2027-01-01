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
