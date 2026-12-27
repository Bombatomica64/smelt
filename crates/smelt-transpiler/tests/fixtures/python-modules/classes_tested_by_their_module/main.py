import model
import model as m


def told(value: m.Order | int | str) -> str:
    if isinstance(value, m.Order):
        return f"order {value.total}"
    if isinstance(value, (int, model.Refund)):
        return "number"
    return value


def kind(value: object) -> bool:
    return isinstance(value, m.Refund)


print(
    told(m.Order(3)),
    told(model.Refund(4)),
    told(5),
    told("s"),
    kind(m.Order(1)),
    kind(m.Refund(1)),
)
