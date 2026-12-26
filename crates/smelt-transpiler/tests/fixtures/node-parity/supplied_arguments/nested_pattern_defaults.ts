function b({ p = 1, q = p + 1 }: { p?: number; q?: number } = {}, z = p + q): string {
  return `${p}|${q}|${z}`;
}
console.log(b(), b({ p: 5 }), b({}, 9), b.length);
export {};
