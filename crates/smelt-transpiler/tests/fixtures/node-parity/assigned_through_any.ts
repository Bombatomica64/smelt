// `Object.assign` and `delete` through `any`: nothing says which types the object has then.
interface Point { x: number; y: number }
interface Label { text: string; size?: number }

function merge(target: any, json: string): void {
  Object.assign(target, JSON.parse(json));
}
function drop(target: any, key: string): void {
  delete target[key];
}

const point: Point = { x: 1, y: 2 };
const same = point;
merge(point, '{"x":"far","z":3}');
console.log(point.x, typeof same.x, `${same.x}`, JSON.stringify(same));
console.log(point, point.y + 1);

const label: Label = { text: "a", size: 4 };
merge(label, '{"size":"wide","text":["b"]}');
console.log(label.size, label.text, typeof label.size);
drop(label, "text");
console.log(label.text, "text" in label, JSON.stringify(label));

const kept: Point = { x: 5, y: 6 };
drop(kept, "y");
console.log(kept.y, Object.keys(kept), kept.x + 1);
merge(kept, '{"y":7}');
console.log(kept.y, kept.x + kept.y, kept);
