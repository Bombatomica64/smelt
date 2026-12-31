export {};
interface Point { x: number; y: number }
class Marker {
  first(o: unknown): void { (o as Record<string, unknown>)["label"] = "p"; }
  second(o: unknown): void { (o as Record<string, unknown>)["name"] = "q"; }
}
function report(point: Point, by: Marker, which: "first" | "second"): void {
  by[which](point);
  for (const key of Object.keys(point) as (keyof Point)[]) console.log(key, point[key]);
}
report({ x: 1, y: 2 }, new Marker(), "first");
report({ x: 3, y: 4 }, new Marker(), "second");
