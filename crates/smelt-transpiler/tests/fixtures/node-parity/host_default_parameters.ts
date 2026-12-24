// A parameter whose default is a host object: the default is what an omitted or `undefined` argument reads.
const show = (...xs: unknown[]) => console.log(...xs);
function a(u = new URL("http://a.b")) {
  return u.href;
}
function b(h = new Headers({ x: "1" })) {
  return h.get("x");
}
function c(r = new Request("http://a.b/q")) {
  return r.url;
}
function d(r = new Response("t", { status: 201 })) {
  return r.status;
}
function e(p = new URLSearchParams("k=v")) {
  return p.get("k");
}
function f(x = new Uint8Array([1, 2])) {
  return x.length;
}
function g(x = new Error("no")) {
  return x.message;
}
function h(x = new AbortController()) {
  return x.signal.aborted;
}
function i(x = new Blob(["abc"])) {
  return x.size;
}
function j(x = new ArrayBuffer(4)) {
  return x.byteLength;
}
function k(x = new WeakMap<object, number>()) {
  return x.has({});
}
function l(x = new TextEncoder()) {
  return x.encode("ab").length;
}
function m(x = new FormData()) {
  return x.has("q");
}
function n(x = Promise.resolve(1)) {
  return x instanceof Promise;
}
function o(x = Symbol("s")) {
  return x.toString();
}
show(a(), b(), c(), d(), e(), f(), g(), h(), i(), j(), k(), l(), m(), n(), o());
show(a(new URL("http://c.d")), b(new Headers()), g(new TypeError("t")), a(undefined));
const arrow = (h = new Headers({ x: "2" }), r = new Response("t", { status: 202 })) =>
  `${h.get("x")}${r.status}`;
class Client {
  send(r = new Request("http://a.b/m"), body = new Uint8Array([1, 2, 3])) {
    return `${r.url} ${body.length}`;
  }
}
show(
  arrow(),
  arrow(undefined, new Response("u")),
  new Client().send(),
  new Client().send(undefined, new Uint8Array(1)),
);
export {};
