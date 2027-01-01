// A method every object inherits (`toString`, `hasOwnProperty`, ..) runs on the value it is
// called on, however that value is stored and whether or not `?.` precedes the name.
type Two = string | { a: number };
type Plain = null | number | string | number[] | { [key: string]: number };
type Counts = { [key: string]: number };

function first<T>(items: T[]): T | undefined {
  return items[0];
}

const two = JSON.parse('{"a":1}') as Two;
console.log(two.toString());
console.log(first([two])?.toString());
console.log(first([two])?.hasOwnProperty("a"), first([two])?.hasOwnProperty("b"));
console.log(typeof first([two])?.toString);

const parsed: Plain = JSON.parse('{"b":1}');
console.log(parsed?.toString(), first([parsed])?.toString(), first([parsed])?.toLocaleString());
console.log(first([parsed])?.valueOf());
console.log(first([[1, 2] as Plain])?.toString(), first([3 as Plain])?.toString());
console.log(first([null as Plain])?.toString());

const untyped: any = JSON.parse('{"b":1}');
const spelled = untyped.toLocaleString();
console.log(untyped.toString(), untyped?.toString(), spelled);

const counts: Counts = { k: 1 };
console.log(first([counts])?.toString(), first([counts])?.toLocaleString());
console.log(first([counts])?.hasOwnProperty("k"), first([] as Counts[])?.toString());
