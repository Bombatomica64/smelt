type Input =
  | { value: { type: "a"; n: number }[] }
  | { value: { type: "b"; s: string }[] };
const f = (input: Input): string => {
  const g = input.value[0].type;
  return g + input.value.length;
};
console.log(f({ value: [{ type: "b", s: "str" }, { type: "b", s: "2" }] }));
console.log(f({ value: [{ type: "a", n: 2 }, { type: "a", n: 3 }] }));

// The list on its own, a list of lists, and elements that are no literals.
type Rows = { x: number }[] | { y: string }[];
function show(rows: Rows): string {
  return JSON.stringify(rows);
}
console.log(show([{ x: 1 }, { x: 2 }]), show([{ y: "q" }]), show([]));
function flat(rows: number[] | string[]): string {
  return rows.join("+");
}
const one = 1;
console.log(flat([one, 2]), flat(["a", `b`]));
function grid(rows: { x: number }[][] | string[][]): string {
  return JSON.stringify(rows);
}
console.log(grid([[{ x: 1 }], [{ x: 2 }]]), grid([["a"], ["b", "c"]]));

// The list built in the literal is the object the callee writes to.
const held: { rows: { x: number }[] } | { rows: { y: string }[] } = { rows: [{ x: 5 }] };
const same = held;
if ("x" in same.rows[0]) {
  same.rows[0].x = 6;
}
console.log(JSON.stringify(held));
