let xs: O[] = [];
function hook(): void { xs.push(new O(9)); }
class O { constructor(public n: number) {} toString(): string { hook(); return 'o' + this.n; } }
xs = [new O(1), new O(2)];
console.log(String(xs[0]), xs.length);
