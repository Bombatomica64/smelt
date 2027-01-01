// Members named by an index come before the others, in number order.
class A { b = 1; 7 = 3; a = "x"; 2 = "two"; }
class B extends A { 5 = 5; c = 0; 1 = 1; }
interface Row { z: number; 3: string; 1: string }
const row: Row = { z: 1, 3: "c", 1: "a" };
console.log(Object.keys(new A()).join(), Object.keys(new B()).join(), Object.keys(row).join());
console.log(new A(), new B(), row);
console.log(JSON.stringify(new A()), JSON.stringify(row), JSON.stringify({ ...new B() }));
for (const key in row) console.log(key);
const any: any = new B(); console.log(Object.keys(any).join(), Object.values(any).join());
console.log(Object.entries(new A()).join("|"));
export {};
