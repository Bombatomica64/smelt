import { readAbove, arrowAbove, Reader, Ns, aliasAbove, bump, earlyRead, obj, arr } from "./lib.ts";
console.log(earlyRead());
console.log(readAbove());
console.log(arrowAbove(), new Reader().read(), Ns.read(), aliasAbove());
bump();
console.log(readAbove(), obj.made, arr.length);
