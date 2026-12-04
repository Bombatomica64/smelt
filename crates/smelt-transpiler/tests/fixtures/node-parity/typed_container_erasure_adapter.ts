// A typed list or string-keyed record handed to a genuinely dynamic `any`
// parameter crosses into the erased carrier through its explicit adapter
// (`IntoSmeltUnknown`, or `SmeltIntoUnknownWith` handed an element erasure).
// The crossing keeps the container's JavaScript identity and every element's
// value, a `number[]` hole included, whatever the element type.
class Point {
  x: number;
  y: number;
  constructor(x: number, y: number) {
    this.x = x;
    this.y = y;
  }
}

const seen: any[] = [];
function keep(value: any): any {
  seen.push(value);
  return value;
}

function kind(value: any): string {
  return value === undefined ? "undef" : value === null ? "null" : typeof value;
}

function describe(value: any): string {
  if (Array.isArray(value)) {
    const kinds: string[] = [];
    for (let index = 0; index < value.length; index++) {
      kinds.push(kind(value[index]));
    }
    return `array(${value.length}):${kinds.join(",")}`;
  }
  if (value !== null && typeof value === "object") {
    const keys = Object.keys(value);
    return `object:${keys.join(",")}:${keys.map((key) => kind(value[key])).join(",")}`;
  }
  return kind(value);
}

const nums: number[] = [1, 2, 3];
const flags: boolean[] = [true, false];
const words: string[] = ["a", "b"];
const scores: Record<string, number> = { a: 1, b: 2 };
const names: Record<string, string> = { first: "x" };
const points: Point[] = [new Point(1, 2)];
const byName: Record<string, Point> = { p: new Point(3, 4) };
const maybe: (number | null)[] = [1, null];
const optional: Record<string, number | undefined> = { a: 1, b: undefined };
const nullable: Record<string, number | null> = { a: null, b: 2 };

console.log(describe(keep(nums)), describe(keep(flags)), describe(keep(words)));
console.log(describe(keep(scores)), describe(keep(names)));
console.log(describe(keep(points)), describe(keep(byName)));
console.log(describe(keep(maybe)), describe(keep(optional)), describe(keep(nullable)));
console.log(keep(nums) === keep(nums), keep(scores) === keep(scores), keep(nums) === keep(words));
console.log(keep(byName) === keep(byName), keep(optional) === keep(nullable), keep(points) === keep(points));
console.log(JSON.stringify(seen.slice(0, 9)));

const holes: number[] = [1];
holes[3] = 4;
console.log(describe(keep(holes)), JSON.stringify(keep(holes)));

const rows: number[][] = [[5, 6]];
rows.forEach((row) => {
  console.log(describe(keep(row)), keep(rows)[0] === keep(row));
});
