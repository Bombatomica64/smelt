// An instance takes the absent value its generic original asks for.
const listed = <V, R>(obj: Record<string, V>, to: (key: string, value: V) => R) => {
  if (!obj) return [];
  return Object.entries(obj).reduce((acc, entry) => {
    acc.push(to(entry[0], entry[1]));
    return acc;
  }, [] as R[]);
};
function counted<V>(obj: Record<string, V>, start: number): { size: number; first: V[] } {
  if (!obj) return { size: start, first: [] };
  return { size: start + Object.keys(obj).length, first: Object.values(obj).slice(0, 1) };
}
console.log(listed({ a: "x", b: "y" }, (key, value) => key + value));
console.log(listed(null as any as Record<string, string>, (key, value) => key + value));
console.log(listed(undefined as any as Record<string, number>, () => 1));
console.log(counted({ a: 1, b: 2 }, 3), counted(null as any as Record<string, number>, 3));
