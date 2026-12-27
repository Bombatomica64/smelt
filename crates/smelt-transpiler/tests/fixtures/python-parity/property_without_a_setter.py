class Job:
    done: bool

    def finish(self) -> None:
        self.done = True


class Always(Job):
    @property
    def done(self) -> bool:  # type: ignore
        return True


def finish(job: Job) -> str:
    try:
        job.finish()
    except AttributeError as error:
        return str(error)
    return f"done {job.done}"


print(finish(Job()), finish(Always()))
