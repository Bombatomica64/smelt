import { A, Cfg } from "./m.ts";
import * as M from "./m.ts";
import { Shown } from "./m.ts";

// A string key off a namespace is the member it names.
A.B.v = 5;
A.B["w"] = 7;
Cfg["level"] = 3;
console.log(A.B.get(), A.B.v, A.B.w, A.B["w"], Cfg.get(), Cfg.level);
// A namespace reached through a namespace import is the same object.
console.log(Object.keys(M.Shown).join(","), Object.keys(Shown).join(","), M["Shown"].open);
