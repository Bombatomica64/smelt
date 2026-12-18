import { Alias } from "./base.ts";

const app = new Alias();
// The call goes through the erased field; its result is checked back into the
// class `Alias` names, so `list` is the class's method.
const again = app.register("a", 1);
console.log(again.list(), app.register("b", 2).list(), again === app);
