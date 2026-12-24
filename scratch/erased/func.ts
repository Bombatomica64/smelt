interface Named { name: string; self?: Named; }
const f: any = function hello() { return 1; };
f.self = f;
const n = f as Named;
console.log(n.name, n.self!.name, n.self!.self!.name);
interface Fn { (): number; again?: Fn; tag: string }
const g: any = () => 3; g.tag = "t"; g.again = g;
const h = g as Fn; console.log(h(), h.again!(), h.again!.again!.tag);
