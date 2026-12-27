function b([p = 1, q = 2]: [number?, number?] = [], z = p + q): string {
  return `${p}|${q}|${z}`;
}
console.log(b(), b([5]), b([undefined, 8]), b([1, 2], 9), b.length);
export {};
