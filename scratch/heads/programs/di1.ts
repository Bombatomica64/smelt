interface Outer { v: number; tag?: string } class Bare { static v = 1; }
const bare: Outer = Bare; console.log("tag" in Bare, "tag" in bare); bare.tag = "x"; console.log("tag" in Bare, "tag" in bare, Object.keys(bare).join());
delete bare.tag; console.log("tag" in Bare, "tag" in bare, bare.tag, Object.keys(bare).join());
export {};
