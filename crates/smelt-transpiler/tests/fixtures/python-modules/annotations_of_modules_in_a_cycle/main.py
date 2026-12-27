from owner import Owner, title
from report import attach

owner = Owner("ann")
print(title(owner))
made = attach(owner, "year")
print(title(owner), made.owner.name)
