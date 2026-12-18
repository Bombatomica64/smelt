// `x` and `y` in the later blocks name what the first block exports, as
// `tsc` binds them (`Util.x`); a block's own `t` is still its own.
namespace Util {
  const t = 1;
  export const x = t + 10;
}
namespace Util {
  const t = 2;
  export const y = t + x;
}
namespace Util {
  export function z(): number { return x + y; }
}
console.log(Util.x, Util.y, Util.z());
