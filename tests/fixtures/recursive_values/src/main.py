from basilisk import Async, Opt, Record, Service, ic, nat32, service_update, update


class Node(Record):
    child: Opt["Node"]


class ThisCanister(Service):
    _arg_types = {"echo_node": "Node"}
    _return_types = {"echo_node": "Node"}

    @service_update
    def echo_node(self, node: Node) -> Node: ...


@update
def echo_node(node: Node) -> Node:
    return node


@update
def levels_through_a_call(node: Node) -> Async[nat32]:
    """The levels of `node` that come back when the canister sends it to itself."""
    result = yield ThisCanister(ic.id()).echo_node(node)
    if result.Err is not None:
        ic.trap(result.Err)
    levels, current = 0, result.Ok
    while current is not None:
        levels += 1
        current = current["child"]
    return levels
