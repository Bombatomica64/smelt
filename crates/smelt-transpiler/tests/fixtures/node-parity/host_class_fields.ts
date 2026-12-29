class H { u = new URL("http://a.b/c"); }
class I { d = new Date(0); }
class J { r = /a/g; }
class K { h = new Headers(); }
class L { b = new Blob(["x"]); }
class M { t = new TextEncoder(); }
class N { a = new AbortController(); }
class O { p = new URLSearchParams("a=1"); }
class P { b = new Uint8Array(2); }
class Q { t = new TextDecoder(); }
class R { f = new FormData(); }
class S { r = new Response("x"); }
class T { r = new Request("http://a.b/"); }
class U { e = new Error("x"); }
class V { m = new Map<string, number>(); }
class W { b = new ArrayBuffer(2); }
class X { f = new File(["x"], "n"); }
class Y { p = Promise.resolve(1); }
class Z { w = new WeakMap<object, number>(); }
console.log(new H().u.pathname, new I().d.getTime(), new J().r.source, new K().h.has("a"), new L().b.size);
console.log(new M().t.encode("a").length, new N().a.signal.aborted, new O().p.get("a"), new P().b.length, new Q().t.encoding);
console.log(new R().f.has("a"), new S().r.status, new T().r.url, new U().e.message, new V().m.size, new W().b.byteLength, new X().f.name);
console.log(new Y().p instanceof Promise, new Z().w.has({}));
class Holder { u = new URL("http://a.b/c"); }
class Later { u: URL; constructor(text: string) { this.u = new URL(text); } }
class Maybe { u?: URL; readonly all: URL[] = [new URL("http://x.y/")]; static base = new URL("http://base/"); }
class Derived extends Holder { v = new URL("d?q=1", this.u); }
const h = new Holder();
h.u.pathname = "/z";
console.log(h.u.href, new Holder().u.href, new Later("https://e.f:8080/p#h").u.host);
const m = new Maybe();
console.log(m.u === undefined, m.all[0].href, Maybe.base.host, new Derived().v.href, new Derived().v.searchParams.get("q"));
const generic = <T>(make: () => T): { value: T } => ({ value: make() });
console.log(generic(() => new URL("http://g/")).value.href);
try { new Later("nope"); } catch (error) { console.log((error as Error).name); }
