class Api:
    class Error(Exception):
        pass

    class NotFound(Error):
        def __init__(self, name: str) -> None:
            super().__init__(f"no {name}")
            self.name = name

    class Limits:
        class Exceeded(RuntimeError):
            pass

    def get(self, name: str) -> str:
        if name == "x":
            raise Api.NotFound(name)
        if name == "y":
            raise Api.Limits.Exceeded
        return name


class Outside(Api.Error):
    pass


api = Api()
for name in ["a", "x", "y"]:
    try:
        print(api.get(name))
    except Api.NotFound as error:
        print("not found", error.name, error, repr(error))
    except (Api.Limits.Exceeded, Api.Error) as error:
        print("other", repr(error), isinstance(error, RuntimeError))
try:
    raise Outside("o")
except Api.Error as error:
    print(repr(error), type(error).__name__, isinstance(error, Outside))
kept: Api.Error = Api.NotFound("k")
print(kept, isinstance(kept, Api.NotFound))
