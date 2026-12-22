// The union slot is the program's only reason to link its lists.
function addTo(target: string | unknown[] | null, value: unknown): void {
  if (Array.isArray(target)) target.push(value);
}

const names: string[] = ["a"];
addTo(names, "b");
addTo("text", "b");
addTo(null, "b");
names.push("c");
console.log(names.join(), names.length);
