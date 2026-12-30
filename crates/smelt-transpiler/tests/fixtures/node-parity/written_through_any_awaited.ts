interface Point { x: number; y: number }
function put(target: any, value: any): void { target.x = value; }
async function load(value: any): Promise<any> { return value; }
async function run(): Promise<void> {
  const raw: any = [{ x: 1, y: 2 }][0];
  const point: Point = await load(raw);
  put(raw, "awaited");
  console.log(point.x, point.y);
  put(raw, 5);
  console.log(point.x, point.y);
}
run();
