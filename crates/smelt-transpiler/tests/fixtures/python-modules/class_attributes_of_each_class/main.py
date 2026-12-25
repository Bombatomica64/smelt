from base import Base


class Sub(Base):
    pass


Base.add(1)
Sub.add(5)
Sub.add(1)
print(Base.count, Sub.count, Sub().count, Base().count)
Base.add(1)
print(Base.count, Sub.count)
Sub.reset()
print(Base.count, Sub.count)
