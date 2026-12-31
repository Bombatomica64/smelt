export {};
interface Point { x: number; y: number }
class Marker { visit(o: unknown): void { (o as Record<string, unknown>)["label"] = "p"; } }
function report(point: Point, by: any): void {
  by.visit(point);
  for (const key of Object.keys(point) as (keyof Point)[]) console.log(key, point[key]);
}
report({ x: 3, y: 4 }, new Marker());
