interface Point { x: number; y: number }
const text = '{"x":1,"y":2}';
const direct = JSON.parse(text) as Point;
const loose: any = JSON.parse(text);
const typed: Point = loose;
direct.x += 1;
console.log(direct.x + direct.y, typed.x + typed.y);
const other: any = { x: 1 };
other.x = "text";
console.log(other.x);
