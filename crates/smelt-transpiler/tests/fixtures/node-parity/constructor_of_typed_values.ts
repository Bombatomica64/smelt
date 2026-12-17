// `value.constructor` is the class that built the value, whatever its static
// type says.
class Point {
  x: number;
  constructor(x: number) {
    this.x = x;
  }
}
const blob: Blob = new Blob(["ab"], { type: "text/plain" });
const file: Blob = new File(["ab"], "a.txt");
const date: Date = new Date(0);
const point = new Point(1);
console.log(blob.constructor === Blob, file.constructor === File, file.constructor === Blob);
console.log(date.constructor === Date, point.constructor === Point);
