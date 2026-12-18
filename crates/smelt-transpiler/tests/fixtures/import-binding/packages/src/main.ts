import * as one from "./one.ts";
import * as two from "./two.ts";
import { Box } from "libb";
import { built, kind, whole } from "./whole.ts";

console.log(one.called(), two.called());
console.log(one.guarded("q"), one.guarded(1), two.guarded("q"), two.guarded(1));
console.log(one.read(), two.read());
console.log(one.typed({ id: 1, tag: "t" }, { left: 1, right: 2 }), two.typed({ name: "n" }, { first: "f", second: "s" }));
console.log(whole(), built(), kind(new Box("k")), kind(1));
