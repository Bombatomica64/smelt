interface Offer { cost: number; half(): number }
class Good implements Offer { cost: number; constructor(c: number) { this.cost = c; } half(): number { return this.cost / 2; } }
const g = new Good(1);
const views: Offer[] = [g];
g.cost = 5;
console.log(views[0].cost, views[0].half());
