// Types and values are two name spaces: a reference inside a namespace
// resolves in the one its position is in.
type label = string;
namespace Labels {
  export const label = "L";
  export function show(v: label): label { return v + label; }
}

const size = 4;
namespace Sizes {
  export interface size { a: number }
  export const n = size * 2;
  export const s: size = { a: n };
}

console.log(Labels.show("a"), Sizes.n, Sizes.s.a);
