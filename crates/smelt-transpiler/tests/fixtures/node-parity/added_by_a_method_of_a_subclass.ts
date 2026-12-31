export {};
interface Point { x: number; y: number }
class Reader { visit(o: unknown): void { console.log(typeof o); } }
class Marker extends Reader { override visit(o: unknown): void { (o as Record<string, unknown>)["label"] = "p"; } }
function report(point: Point, by: Reader): void {
  by.visit(point);
  for (const key of Object.keys(point) as (keyof Point)[]) console.log(key, point[key]);
}
report({ x: 1, y: 2 }, new Reader());
report({ x: 3, y: 4 }, new Marker());
