class A { b!: B; }
class B { a!: A; }
const a = new A(); const b = new B(); a.b = b; b.a = a;
console.log(a.b.a === a);
let later: A;
function set(): void { later = a; }
set();
console.log(later!.b === b);
