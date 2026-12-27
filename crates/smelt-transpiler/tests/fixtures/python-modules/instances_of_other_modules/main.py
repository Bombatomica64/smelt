import lib
from lib import a, b, c, d, e


print(a(1), b(1))
print(c(1))
print(d(1))
print(e("x"), e("x", "y"))
print(lib.a(1))
print(lib.b(1))
print(lib.c(1))
print(lib.d(1), lib.use())
