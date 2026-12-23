function widen<T>(items: T[], n: number): number {
  items.length = n;
  let missing = 0;
  for (const item of items) {
    if (item === undefined) { missing++; }
  }
  return missing;
}
function widenNew<T>(items: T[], n: number): number {
  const made = new Array<T>(n);
  let missing = 0;
  for (const item of made) {
    if (item === undefined) { missing++; }
  }
  return missing;
}
console.log(widen(["a"], 3), widen([1], 3), widen([true], 2), widenNew(["a"], 3));
