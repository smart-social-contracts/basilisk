from basilisk import query, update, text


@query
def query1() -> bool:
    return True


@update(strangers=True)
def update1() -> str:
    return 'SomeService update1'


@update(strangers=True)
def echo_text(payload: text) -> text:
    return payload
