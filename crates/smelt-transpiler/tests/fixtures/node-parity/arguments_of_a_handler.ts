// `Context` is not imported, and its argument has no name.
import { App } from "./app.ts";

const app = new App<{ key: string }>({ key: "k" });
const one = app.get("/a", context => context.text(`one ${context.env.key}`));
const three = app.get(context => {
  context.env.key += "!";
  return context.text(context.env.key);
});
console.log(one, three);
console.log(app.get("/b", context => context.env.key));
