from base import Base


class Sub(Base):
    pass


one = Sub.make(3)
print(one.part, type(one).__name__, type(one.twin()).__name__, one.twin().part.n)
held: Base = Sub()
print(type(held.make(1)).__name__, type(held.twin()).__name__)
