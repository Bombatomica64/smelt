export {};
interface Point { x: number; y: number }
function refuse(point: Point): never { throw point; }
function report(point: Point): void {
  try { refuse(point); } catch (caught) { (caught as Record<string, unknown>)["label"] = "p"; }
  for (const key of Object.keys(point) as (keyof Point)[]) console.log(key, point[key]);
}
report({ x: 1, y: 2 });
