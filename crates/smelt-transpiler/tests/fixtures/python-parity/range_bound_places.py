"""A `range` loop reads its start, stop and step once, wherever they are stored."""


class Inner:
    def __init__(self, n: int) -> None:
        self.n = n


class Box:
    def __init__(self, n: int) -> None:
        self.n = n
        self.inner = Inner(n)


count = 0


def field_start() -> None:
    box = Box(1)
    out: list[int] = []
    for i in range(box.n, 9, 3):
        box.n += 2
        out.append(i)
        if len(out) > 20:
            break
    print("field_start", out, box.n)


def field_start_reversed() -> None:
    box = Box(1)
    out: list[int] = []
    for i in reversed(range(box.n, 9, 3)):
        box.n += 2
        out.append(i)
        if len(out) > 20:
            break
    print("field_start_reversed", out, box.n)


def field_stop() -> None:
    box = Box(4)
    out: list[int] = []
    for i in range(box.n):
        box.n += 1
        out.append(i)
        if len(out) > 20:
            break
    print("field_stop", out, box.n)


def field_stop_reversed() -> None:
    box = Box(4)
    out: list[int] = []
    for i in reversed(range(box.n)):
        box.n += 1
        out.append(i)
        if len(out) > 20:
            break
    print("field_stop_reversed", out, box.n)


def field_up_to() -> None:
    box = Box(4)
    out: list[int] = []
    for i in range(1, box.n, 2):
        box.n = 0
        out.append(i)
        if len(out) > 20:
            break
    print("field_up_to", out, box.n)


def field_up_to_reversed() -> None:
    box = Box(4)
    out: list[int] = []
    for i in reversed(range(1, box.n, 2)):
        box.n = 0
        out.append(i)
        if len(out) > 20:
            break
    print("field_up_to_reversed", out, box.n)


def field_step() -> None:
    box = Box(4)
    out: list[int] = []
    for i in range(0, 10, box.n):
        box.n = 1
        out.append(i)
        if len(out) > 20:
            break
    print("field_step", out, box.n)


def field_step_reversed() -> None:
    box = Box(4)
    out: list[int] = []
    for i in reversed(range(0, 10, box.n)):
        box.n = 1
        out.append(i)
        if len(out) > 20:
            break
    print("field_step_reversed", out, box.n)


def field_down() -> None:
    box = Box(-3)
    out: list[int] = []
    for i in range(9, 0, box.n):
        box.n = 5
        out.append(i)
        if len(out) > 20:
            break
    print("field_down", out, box.n)


def field_down_reversed() -> None:
    box = Box(-3)
    out: list[int] = []
    for i in reversed(range(9, 0, box.n)):
        box.n = 5
        out.append(i)
        if len(out) > 20:
            break
    print("field_down_reversed", out, box.n)


def nested_start() -> None:
    box = Box(1)
    out: list[int] = []
    for i in range(box.inner.n, 9, 3):
        box.inner.n += 2
        out.append(i)
        if len(out) > 20:
            break
    print("nested_start", out, box.inner.n)


def nested_start_reversed() -> None:
    box = Box(1)
    out: list[int] = []
    for i in reversed(range(box.inner.n, 9, 3)):
        box.inner.n += 2
        out.append(i)
        if len(out) > 20:
            break
    print("nested_start_reversed", out, box.inner.n)


def nested_stop() -> None:
    box = Box(4)
    out: list[int] = []
    for i in range(box.inner.n):
        box.inner.n += 1
        out.append(i)
        if len(out) > 20:
            break
    print("nested_stop", out, box.inner.n)


def nested_stop_reversed() -> None:
    box = Box(4)
    out: list[int] = []
    for i in reversed(range(box.inner.n)):
        box.inner.n += 1
        out.append(i)
        if len(out) > 20:
            break
    print("nested_stop_reversed", out, box.inner.n)


def nested_up_to() -> None:
    box = Box(4)
    out: list[int] = []
    for i in range(1, box.inner.n, 2):
        box.inner.n = 0
        out.append(i)
        if len(out) > 20:
            break
    print("nested_up_to", out, box.inner.n)


def nested_up_to_reversed() -> None:
    box = Box(4)
    out: list[int] = []
    for i in reversed(range(1, box.inner.n, 2)):
        box.inner.n = 0
        out.append(i)
        if len(out) > 20:
            break
    print("nested_up_to_reversed", out, box.inner.n)


def nested_step() -> None:
    box = Box(4)
    out: list[int] = []
    for i in range(0, 10, box.inner.n):
        box.inner.n = 1
        out.append(i)
        if len(out) > 20:
            break
    print("nested_step", out, box.inner.n)


def nested_step_reversed() -> None:
    box = Box(4)
    out: list[int] = []
    for i in reversed(range(0, 10, box.inner.n)):
        box.inner.n = 1
        out.append(i)
        if len(out) > 20:
            break
    print("nested_step_reversed", out, box.inner.n)


def nested_down() -> None:
    box = Box(-3)
    out: list[int] = []
    for i in range(9, 0, box.inner.n):
        box.inner.n = 5
        out.append(i)
        if len(out) > 20:
            break
    print("nested_down", out, box.inner.n)


def nested_down_reversed() -> None:
    box = Box(-3)
    out: list[int] = []
    for i in reversed(range(9, 0, box.inner.n)):
        box.inner.n = 5
        out.append(i)
        if len(out) > 20:
            break
    print("nested_down_reversed", out, box.inner.n)


def module_start() -> None:
    global count
    count = 1
    out: list[int] = []
    for i in range(count, 9, 3):
        count += 2
        out.append(i)
        if len(out) > 20:
            break
    print("module_start", out, count)


def module_start_reversed() -> None:
    global count
    count = 1
    out: list[int] = []
    for i in reversed(range(count, 9, 3)):
        count += 2
        out.append(i)
        if len(out) > 20:
            break
    print("module_start_reversed", out, count)


def module_stop() -> None:
    global count
    count = 4
    out: list[int] = []
    for i in range(count):
        count += 1
        out.append(i)
        if len(out) > 20:
            break
    print("module_stop", out, count)


def module_stop_reversed() -> None:
    global count
    count = 4
    out: list[int] = []
    for i in reversed(range(count)):
        count += 1
        out.append(i)
        if len(out) > 20:
            break
    print("module_stop_reversed", out, count)


def module_up_to() -> None:
    global count
    count = 4
    out: list[int] = []
    for i in range(1, count, 2):
        count = 0
        out.append(i)
        if len(out) > 20:
            break
    print("module_up_to", out, count)


def module_up_to_reversed() -> None:
    global count
    count = 4
    out: list[int] = []
    for i in reversed(range(1, count, 2)):
        count = 0
        out.append(i)
        if len(out) > 20:
            break
    print("module_up_to_reversed", out, count)


def module_step() -> None:
    global count
    count = 4
    out: list[int] = []
    for i in range(0, 10, count):
        count = 1
        out.append(i)
        if len(out) > 20:
            break
    print("module_step", out, count)


def module_step_reversed() -> None:
    global count
    count = 4
    out: list[int] = []
    for i in reversed(range(0, 10, count)):
        count = 1
        out.append(i)
        if len(out) > 20:
            break
    print("module_step_reversed", out, count)


def module_down() -> None:
    global count
    count = -3
    out: list[int] = []
    for i in range(9, 0, count):
        count = 5
        out.append(i)
        if len(out) > 20:
            break
    print("module_down", out, count)


def module_down_reversed() -> None:
    global count
    count = -3
    out: list[int] = []
    for i in reversed(range(9, 0, count)):
        count = 5
        out.append(i)
        if len(out) > 20:
            break
    print("module_down_reversed", out, count)


def element_start() -> None:
    items = [7, 1]
    out: list[int] = []
    for i in range(items[1], 9, 3):
        items[1] += 2
        out.append(i)
        if len(out) > 20:
            break
    print("element_start", out, items[1])


def element_start_reversed() -> None:
    items = [7, 1]
    out: list[int] = []
    for i in reversed(range(items[1], 9, 3)):
        items[1] += 2
        out.append(i)
        if len(out) > 20:
            break
    print("element_start_reversed", out, items[1])


def element_stop() -> None:
    items = [7, 4]
    out: list[int] = []
    for i in range(items[1]):
        items[1] += 1
        out.append(i)
        if len(out) > 20:
            break
    print("element_stop", out, items[1])


def element_stop_reversed() -> None:
    items = [7, 4]
    out: list[int] = []
    for i in reversed(range(items[1])):
        items[1] += 1
        out.append(i)
        if len(out) > 20:
            break
    print("element_stop_reversed", out, items[1])


def element_up_to() -> None:
    items = [7, 4]
    out: list[int] = []
    for i in range(1, items[1], 2):
        items[1] = 0
        out.append(i)
        if len(out) > 20:
            break
    print("element_up_to", out, items[1])


def element_up_to_reversed() -> None:
    items = [7, 4]
    out: list[int] = []
    for i in reversed(range(1, items[1], 2)):
        items[1] = 0
        out.append(i)
        if len(out) > 20:
            break
    print("element_up_to_reversed", out, items[1])


def element_step() -> None:
    items = [7, 4]
    out: list[int] = []
    for i in range(0, 10, items[1]):
        items[1] = 1
        out.append(i)
        if len(out) > 20:
            break
    print("element_step", out, items[1])


def element_step_reversed() -> None:
    items = [7, 4]
    out: list[int] = []
    for i in reversed(range(0, 10, items[1])):
        items[1] = 1
        out.append(i)
        if len(out) > 20:
            break
    print("element_step_reversed", out, items[1])


def element_down() -> None:
    items = [7, -3]
    out: list[int] = []
    for i in range(9, 0, items[1]):
        items[1] = 5
        out.append(i)
        if len(out) > 20:
            break
    print("element_down", out, items[1])


def element_down_reversed() -> None:
    items = [7, -3]
    out: list[int] = []
    for i in reversed(range(9, 0, items[1])):
        items[1] = 5
        out.append(i)
        if len(out) > 20:
            break
    print("element_down_reversed", out, items[1])


def value_start() -> None:
    held = {"n": 1}
    out: list[int] = []
    for i in range(held["n"], 9, 3):
        held["n"] += 2
        out.append(i)
        if len(out) > 20:
            break
    print("value_start", out, held["n"])


def value_start_reversed() -> None:
    held = {"n": 1}
    out: list[int] = []
    for i in reversed(range(held["n"], 9, 3)):
        held["n"] += 2
        out.append(i)
        if len(out) > 20:
            break
    print("value_start_reversed", out, held["n"])


def value_stop() -> None:
    held = {"n": 4}
    out: list[int] = []
    for i in range(held["n"]):
        held["n"] += 1
        out.append(i)
        if len(out) > 20:
            break
    print("value_stop", out, held["n"])


def value_stop_reversed() -> None:
    held = {"n": 4}
    out: list[int] = []
    for i in reversed(range(held["n"])):
        held["n"] += 1
        out.append(i)
        if len(out) > 20:
            break
    print("value_stop_reversed", out, held["n"])


def value_up_to() -> None:
    held = {"n": 4}
    out: list[int] = []
    for i in range(1, held["n"], 2):
        held["n"] = 0
        out.append(i)
        if len(out) > 20:
            break
    print("value_up_to", out, held["n"])


def value_up_to_reversed() -> None:
    held = {"n": 4}
    out: list[int] = []
    for i in reversed(range(1, held["n"], 2)):
        held["n"] = 0
        out.append(i)
        if len(out) > 20:
            break
    print("value_up_to_reversed", out, held["n"])


def value_step() -> None:
    held = {"n": 4}
    out: list[int] = []
    for i in range(0, 10, held["n"]):
        held["n"] = 1
        out.append(i)
        if len(out) > 20:
            break
    print("value_step", out, held["n"])


def value_step_reversed() -> None:
    held = {"n": 4}
    out: list[int] = []
    for i in reversed(range(0, 10, held["n"])):
        held["n"] = 1
        out.append(i)
        if len(out) > 20:
            break
    print("value_step_reversed", out, held["n"])


def value_down() -> None:
    held = {"n": -3}
    out: list[int] = []
    for i in range(9, 0, held["n"]):
        held["n"] = 5
        out.append(i)
        if len(out) > 20:
            break
    print("value_down", out, held["n"])


def value_down_reversed() -> None:
    held = {"n": -3}
    out: list[int] = []
    for i in reversed(range(9, 0, held["n"])):
        held["n"] = 5
        out.append(i)
        if len(out) > 20:
            break
    print("value_down_reversed", out, held["n"])


def inside_start() -> None:
    rows = [[7, 1]]
    out: list[int] = []
    for i in range(rows[0][1], 9, 3):
        rows[0][1] += 2
        out.append(i)
        if len(out) > 20:
            break
    print("inside_start", out, rows[0][1])


def inside_start_reversed() -> None:
    rows = [[7, 1]]
    out: list[int] = []
    for i in reversed(range(rows[0][1], 9, 3)):
        rows[0][1] += 2
        out.append(i)
        if len(out) > 20:
            break
    print("inside_start_reversed", out, rows[0][1])


def inside_stop() -> None:
    rows = [[7, 4]]
    out: list[int] = []
    for i in range(rows[0][1]):
        rows[0][1] += 1
        out.append(i)
        if len(out) > 20:
            break
    print("inside_stop", out, rows[0][1])


def inside_stop_reversed() -> None:
    rows = [[7, 4]]
    out: list[int] = []
    for i in reversed(range(rows[0][1])):
        rows[0][1] += 1
        out.append(i)
        if len(out) > 20:
            break
    print("inside_stop_reversed", out, rows[0][1])


def inside_up_to() -> None:
    rows = [[7, 4]]
    out: list[int] = []
    for i in range(1, rows[0][1], 2):
        rows[0][1] = 0
        out.append(i)
        if len(out) > 20:
            break
    print("inside_up_to", out, rows[0][1])


def inside_up_to_reversed() -> None:
    rows = [[7, 4]]
    out: list[int] = []
    for i in reversed(range(1, rows[0][1], 2)):
        rows[0][1] = 0
        out.append(i)
        if len(out) > 20:
            break
    print("inside_up_to_reversed", out, rows[0][1])


def inside_step() -> None:
    rows = [[7, 4]]
    out: list[int] = []
    for i in range(0, 10, rows[0][1]):
        rows[0][1] = 1
        out.append(i)
        if len(out) > 20:
            break
    print("inside_step", out, rows[0][1])


def inside_step_reversed() -> None:
    rows = [[7, 4]]
    out: list[int] = []
    for i in reversed(range(0, 10, rows[0][1])):
        rows[0][1] = 1
        out.append(i)
        if len(out) > 20:
            break
    print("inside_step_reversed", out, rows[0][1])


def inside_down() -> None:
    rows = [[7, -3]]
    out: list[int] = []
    for i in range(9, 0, rows[0][1]):
        rows[0][1] = 5
        out.append(i)
        if len(out) > 20:
            break
    print("inside_down", out, rows[0][1])


def inside_down_reversed() -> None:
    rows = [[7, -3]]
    out: list[int] = []
    for i in reversed(range(9, 0, rows[0][1])):
        rows[0][1] = 5
        out.append(i)
        if len(out) > 20:
            break
    print("inside_down_reversed", out, rows[0][1])


def boxed_start() -> None:
    boxes = [Box(1)]
    out: list[int] = []
    for i in range(boxes[0].n, 9, 3):
        boxes[0].n += 2
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_start", out, boxes[0].n)


def boxed_start_reversed() -> None:
    boxes = [Box(1)]
    out: list[int] = []
    for i in reversed(range(boxes[0].n, 9, 3)):
        boxes[0].n += 2
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_start_reversed", out, boxes[0].n)


def boxed_stop() -> None:
    boxes = [Box(4)]
    out: list[int] = []
    for i in range(boxes[0].n):
        boxes[0].n += 1
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_stop", out, boxes[0].n)


def boxed_stop_reversed() -> None:
    boxes = [Box(4)]
    out: list[int] = []
    for i in reversed(range(boxes[0].n)):
        boxes[0].n += 1
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_stop_reversed", out, boxes[0].n)


def boxed_up_to() -> None:
    boxes = [Box(4)]
    out: list[int] = []
    for i in range(1, boxes[0].n, 2):
        boxes[0].n = 0
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_up_to", out, boxes[0].n)


def boxed_up_to_reversed() -> None:
    boxes = [Box(4)]
    out: list[int] = []
    for i in reversed(range(1, boxes[0].n, 2)):
        boxes[0].n = 0
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_up_to_reversed", out, boxes[0].n)


def boxed_step() -> None:
    boxes = [Box(4)]
    out: list[int] = []
    for i in range(0, 10, boxes[0].n):
        boxes[0].n = 1
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_step", out, boxes[0].n)


def boxed_step_reversed() -> None:
    boxes = [Box(4)]
    out: list[int] = []
    for i in reversed(range(0, 10, boxes[0].n)):
        boxes[0].n = 1
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_step_reversed", out, boxes[0].n)


def boxed_down() -> None:
    boxes = [Box(-3)]
    out: list[int] = []
    for i in range(9, 0, boxes[0].n):
        boxes[0].n = 5
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_down", out, boxes[0].n)


def boxed_down_reversed() -> None:
    boxes = [Box(-3)]
    out: list[int] = []
    for i in reversed(range(9, 0, boxes[0].n)):
        boxes[0].n = 5
        out.append(i)
        if len(out) > 20:
            break
    print("boxed_down_reversed", out, boxes[0].n)


class Flag:
    def __init__(self, on: int) -> None:
        self.on = on


def flags() -> None:
    # A `bool` in an `int` place counts as its number.
    flag = Flag(True)
    for i in range(flag.on, 3):
        print(i)
    for i in range(True, 3):
        print(i)
    for i in reversed(range(flag.on, 3, flag.on)):
        print(i)


def bump(box: Box) -> int:
    box.n += 10
    return box.n


def order() -> None:
    # Each is read before the next one is evaluated.
    box = Box(1)
    for i in range(box.n, bump(box), box.n - 8):
        print(i)
    print(box.n)


field_start()
field_start_reversed()
field_stop()
field_stop_reversed()
field_up_to()
field_up_to_reversed()
field_step()
field_step_reversed()
field_down()
field_down_reversed()
nested_start()
nested_start_reversed()
nested_stop()
nested_stop_reversed()
nested_up_to()
nested_up_to_reversed()
nested_step()
nested_step_reversed()
nested_down()
nested_down_reversed()
module_start()
module_start_reversed()
module_stop()
module_stop_reversed()
module_up_to()
module_up_to_reversed()
module_step()
module_step_reversed()
module_down()
module_down_reversed()
element_start()
element_start_reversed()
element_stop()
element_stop_reversed()
element_up_to()
element_up_to_reversed()
element_step()
element_step_reversed()
element_down()
element_down_reversed()
value_start()
value_start_reversed()
value_stop()
value_stop_reversed()
value_up_to()
value_up_to_reversed()
value_step()
value_step_reversed()
value_down()
value_down_reversed()
inside_start()
inside_start_reversed()
inside_stop()
inside_stop_reversed()
inside_up_to()
inside_up_to_reversed()
inside_step()
inside_step_reversed()
inside_down()
inside_down_reversed()
boxed_start()
boxed_start_reversed()
boxed_stop()
boxed_stop_reversed()
boxed_up_to()
boxed_up_to_reversed()
boxed_step()
boxed_step_reversed()
boxed_down()
boxed_down_reversed()
flags()
order()
