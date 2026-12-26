from jobs import join, neg, one
from lib import reg
import jobs


print(one(1), jobs.two(1), join("a"), jobs.join("a", b="c"), join.calls)
print([f(10) for f in reg.known], neg(3), jobs.neg.calls)
