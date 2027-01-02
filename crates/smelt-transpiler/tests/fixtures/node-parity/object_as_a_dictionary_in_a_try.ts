// The only cast of an object to a dictionary is inside a `try`, where it can throw.
interface Point { v: string; w: number }
const point: Point = { v: "5", w: 1 };
function look(raw: unknown): void {
  try {
    const seen: Record<string, number> = raw as Record<string, number>;
    console.log(seen.v, typeof seen.v, seen.v * 2, seen.w, seen.none);
  } catch {
    console.log("threw");
  }
}
look(point);
