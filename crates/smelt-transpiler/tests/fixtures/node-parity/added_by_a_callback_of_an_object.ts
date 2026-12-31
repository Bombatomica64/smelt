export {};
interface Point { x: number; y: number }
// The callback is read off an object where it is handed on.
const ops = { mark: (o: unknown): void => { (o as Record<string, unknown>)["label"] = "p"; } };
function report(point: Point): void {
  [point].forEach(ops.mark);
  for (const key of Object.keys(point) as (keyof Point)[]) console.log(key, point[key]);
}
report({ x: 1, y: 2 });
