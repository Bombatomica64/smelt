interface Point { x: number; y: number }
function put(target: any, value: any): void { target.x = value; }
function attempt(run: () => number): string {
  try { return `got ${run()}`; } catch (error) { return error instanceof TypeError ? "TypeError" : "other"; }
}
const point: Point = { x: 1, y: 2 };
put(point, "big");
console.log(attempt(() => point.x * 2));
console.log(attempt(() => point.x.toFixed(1).length));
put(point, 4);
console.log(attempt(() => point.x * 2));
