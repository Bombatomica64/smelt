interface Counter {
  count: number;
  label: string;
}
const counter: Counter = { count: 1, label: "a" };

function raise(target: object, key: string, value: number): number {
  Reflect.set(target, key, value);
  return value;
}
function raiseCount(value: number): number {
  Reflect.set(counter, "count", value);
  return value;
}
function read(own: Counter): string {
  return [
    own.count + raiseCount(10),
    own.count,
    own.count + raise(own, "count", 20),
    own.count,
  ].join(" ");
}
function text(own: Counter): string {
  return `${own.label} ${Reflect.set(own, "label", "b")} ${own.label}`;
}
function pair(first: number, second: number, third: number): string {
  return `${first} ${second} ${third}`;
}
console.log(read(counter));
console.log(text(counter));
console.log(pair(counter.count, raiseCount(30), counter.count));
const { count } = counter;
console.log(count, raise(counter, "count", 40), counter.count, count);
export {};
