export {};
type Plain = { size: number };
const one: Plain = JSON.parse('{"a":1,"size":2,"b":3}') as any;
const two: Plain = JSON.parse('{"b":4,"size":5,"c":6}') as any;
const both: Plain = { ...one, ...two };
console.log(JSON.stringify(both), JSON.stringify(one), JSON.stringify(two));
