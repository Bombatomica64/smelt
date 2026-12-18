import { Shared } from "./blocks.ts";

namespace Util {
  const t = 1;
  export const x = t + 10;
  export function f(x: number): number { const t = x * 2; return t + Util.x; }
}
namespace Util {
  const t = 2;
  export const y = t + Util.x;
}
console.log(Util.x, Util.y, Util.f(3));

// A function and a class of the same name in two blocks.
namespace Kinds {
  function h(): number { return 1; }
  class K { v = 10; }
  export function a(): number { return h() + new K().v; }
}
namespace Kinds {
  function h(): number { return 2; }
  class K { v = 20; }
  export function b(): number { return h() + new K().v; }
}
console.log(Kinds.a(), Kinds.b());

// The same in the blocks of a nested namespace.
namespace Outer {
  export namespace Inner {
    const t = 3;
    export const p = t;
  }
}
namespace Outer {
  export namespace Inner {
    const t = 4;
    export const q = t + Outer.Inner.p;
  }
}
console.log(Outer.Inner.p, Outer.Inner.q);

// One block keeps `t`, another exports it.
namespace Mixed {
  const t = 1;
  export const a = t;
}
namespace Mixed {
  export const t = 7;
}
console.log(Mixed.a, Mixed.t);

// What a block keeps is no member of the namespace object.
namespace Cfg {
  const hidden = 1;
  export const a = hidden + 1;
}
namespace Cfg {
  const hidden = 5;
  export const b = hidden;
}
console.log(Object.keys(Cfg).join(","), Cfg.a, Cfg.b);

console.log(Shared.first(), Shared.second());
