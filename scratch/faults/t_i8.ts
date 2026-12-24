class B { n = 2; } class H extends B { z = 1; } class Q { m(h: H): number { h.n += 1; const k = h.n; return k; } } 
