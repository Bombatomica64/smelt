class Q { m(h: H): string { h.st = 'b'; return h.st + h.lit; } } type S = 'a' | 'b'; class H { st = 'a' as S; readonly lit = 'z'; c = K; } const K = 5; console.log(new Q().m(new H()));
