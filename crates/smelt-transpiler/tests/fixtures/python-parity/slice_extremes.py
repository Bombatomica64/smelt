# A slice's step and bounds may be any `int`: the positions are those of
# `range(*slice(start, stop, step).indices(len))`, which never leave the
# sequence however large the step is.
xs: list[int] = [1, 2, 3]
word = "héllo"
big = int("9223372036854775807")
low = -big - 1

print(xs[1::big], xs[2::big], xs[::big], xs[-1::big], xs[2::big - 1])
print(xs[::-big], xs[1::-big], xs[::low], xs[2::low], xs[0::low])
print(xs[big::-1], xs[low::1], xs[:big:2], xs[:low:-1], xs[low:big:2], xs[big:low:-2])
print(xs[low:big], xs[big:low], xs[big:], xs[:low], xs[low:], xs[:big])
print(word[1::big], word[4::big], word[::-big], word[::low], word[big::-2], word[low:big:3])
print(word[low:big], word[big:low] == "", word[big:] == "")
empty: list[int] = []
print(empty[::big], empty[::low], ""[::big] == "")

ys: list[int] = [1, 2, 3, 4]
del ys[2::big]
print(ys)
ys[1::big] = [20]
print(ys)
ys[::low] = [30]
print(ys)
del ys[::low]
print(ys)
