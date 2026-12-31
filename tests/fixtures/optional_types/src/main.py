from basilisk import nat, Opt, query, Record, Vec


class Element(Record):
    id: str


class Head(Record):
    elements: Vec[Element]


class Html(Record):
    head: Opt[Head]


@query
def get_html() -> Html:
    return {"head": None}


@query
def get_head() -> Opt[Head]:
    return {"elements": []}


@query
def get_head_with_elements() -> Opt[Head]:
    return {"elements": [{"id": "0"}]}


@query
def get_element(element: Opt[Opt[Element]]) -> Opt[Opt[Element]]:
    return element


class Tree(Record):
    size: nat
    label: Opt[str]
    branches: Vec["Tree"]


@query
def describe_tree(tree: Tree, depth: int, unit: Opt[str]) -> str:
    return f"{tree['size']} {tree['label']} {len(tree['branches'])} {depth} {unit}"


@query
def page_size(limit: nat = 10) -> nat:
    return limit


@query
def type_name(value) -> str:
    return type(value).__name__
