class Q { m(h: H): number { return h.o.a + h.f(2) + h.g.b; } } class H { o = { a: 1 }; f = (x: number) => x + 1; g = new G(); } class G { b = 5; } console.log(new Q().m(new H()));
