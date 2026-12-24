interface Offer { cost: number }
class Good { #c: number; constructor(c: number) { this.#c = c; } get cost(): number { return this.#c; } raise(): void { this.#c++; } }
const g = new Good(1);
const views: Offer[] = [g];
g.raise();
console.log(views[0].cost);
