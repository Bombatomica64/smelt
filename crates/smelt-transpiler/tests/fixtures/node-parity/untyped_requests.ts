// Requests and responses made of an untyped init, and bodies handed on.
function build(method: any, headers: any, init: any): Request {
  const made = { method, headers, body: "text" };
  const first = new Request("http://a.test/x", made);
  console.log(first.method, first.headers.get("x-a"));
  return new Request("http://a.test/y", init);
}
const built = build("POST", { "x-a": "1" }, { method: "PUT", headers: { "x-b": "2" } });
console.log(built.method, built.headers.get("x-b"));

const untyped: any = { status: 404, headers: { "x-c": "3" } };
const answer = new Response("no", untyped);
console.log(answer.status, answer.headers.get("x-c"), await answer.text());
const empty: any = {};
console.log(new Response("yes", empty).status, new Request("http://a.test/", empty).method);
const spread = new Response("s", { ...untyped, status: 201 });
console.log(spread.status, spread.headers.get("x-c"));
function optional(init?: ResponseInit): Response {
  return new Response("o", { ...init, headers: { a: "b" } });
}
console.log(optional().status, optional({ status: 202 }).status);

const kind = (body: any) => new Response(body).headers.get("content-type");
console.log(kind(null), kind("x"), kind(undefined), kind(new URLSearchParams("a=1")), kind(new Uint8Array(2)));

function again(body: any, init: any): Response {
  return new Response(body, init);
}
const none = new Response(null, { status: 204 });
const bare: any = none;
console.log(none.body === null, bare.body === null);
const copied = again(bare.body, bare);
console.log(copied.headers.get("content-type"), copied.status, copied.body === null);
const text = new Response("x", { headers: { a: "b" } });
const second = again((text as any).body, text);
console.log(second.headers.get("content-type"), second.headers.get("a"), await second.text());
const streamed = new Response(new Response("y").body);
console.log(streamed.headers.get("content-type"), await streamed.text());
for (const body of [5, true, { a: 1 }, [1, 2]]) {
  const one = again(body, {});
  console.log(await one.text(), one.headers.get("content-type"));
}
const bytes: any = again(new Uint8Array([104, 105]), undefined);
console.log(await again(bytes.body, undefined).text(), bytes.bodyUsed);
const read: any = new Response('{"a":1}', { status: 203 });
console.log(read.bodyUsed, (await read.json()).a, read.bodyUsed, read.status);
console.log(await (new Response("plain") as any).text());
