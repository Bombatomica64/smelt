from span import grown, width

a = (1.0, 3.0)
b = (1.0, 3.0)
print(a == b, len({a, b}), {a: "x"}[b], width(a))
g = grown(1.0)
print(g[0], g[1], width(g), width(grown(2.5)))
