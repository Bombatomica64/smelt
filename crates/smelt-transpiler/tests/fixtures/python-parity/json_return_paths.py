import json


def decode(status, text):
    try:
        return status, json.loads(text)
    except ValueError:
        return status, {"error": text}


def reply(status, text):
    if not text:
        return status, {"empty": True}
    else:
        return status, json.loads(text)


code, value = decode(200, '{"count": 3}')
print(code + 1, value)
print(decode(400, "bad"))
print(reply(204, ""))
print(reply(200, "[1, 2]"))
