let xs: O[] = [];
function hook(): void { xs.length = 0; }
class O { constructor(public n: number) {} toString(): string { hook(); return 'o' + this.n; } }
xs = [new O(1), new O(2)];
console.log(`${xs[1]}`, xs.length);
