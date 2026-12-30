function store(names: unknown, name: unknown): void {
  if (Array.isArray(names)) { names[0] = name; }
}
function swap(names: unknown): void {
  if (Array.isArray(names)) { const first: unknown = names[0]; names[0] = names[1]; names[1] = first; }
}
const a: string[] = ["a", "b"];
store(a, "c");
console.log(a.join());
swap(a);
console.log(a.join());
