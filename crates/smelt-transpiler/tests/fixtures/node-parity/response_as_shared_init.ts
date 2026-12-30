// A `Response` read as the options of another one, where the program shares the options.
function change(target: any): void {
  target.status = 404;
}
const made = new Response("one", { status: 201, statusText: "Made" });
const init: ResponseInit = made;
const again = init;
console.log(again === init, init.status, init.statusText);
const second = new Response("two", init);
console.log(second.status, second.statusText);

const options: ResponseInit = { status: 200 };
change(options);
console.log(options.status, new Response("three", options).status);
