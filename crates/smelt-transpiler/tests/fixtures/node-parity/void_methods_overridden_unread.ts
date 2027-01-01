class Step { run(x: number): void { console.log("step", x); } twice(): void { this.run(1); this.run(2); } }
class Counted extends Step { run(x: number): number { console.log("counted", x); return x; } }
class Named extends Counted { run(x: number): number { return super.run(x + 10) + 1; } }
const steps: Step[] = [new Step(), new Counted(), new Named()];
for (const step of steps) step.twice();
console.log(new Named().run(5));
const counted: Counted = new Named();
console.log(counted.run(1), new Counted().run(2));
abstract class Shape { abstract draw(): void; show(): void { this.draw(); } }
class Square extends Shape { draw(): string { console.log("square"); return "drawn"; } }
const shape: Shape = new Square();
shape.show();
console.log(new Square().draw());
