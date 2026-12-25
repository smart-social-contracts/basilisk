from basilisk import (
    ic,
    init,
    post_upgrade,
    pre_upgrade,
    query,
    update,
    void,
)

message = ""
kept_file_seen_by_post_upgrade = ""


@query
def get_message() -> str:
    return message


@init
def init_(should_trap: bool) -> void:
    ic.print("init_")

    global message
    message = "init_"

    if should_trap:
        ic.trap("init_ trapped")


@pre_upgrade
def pre_upgrade_() -> void:
    ic.print("pre_upgrade_")

    global message
    message = "pre_upgrade_"


@post_upgrade
def post_upgrade_(should_trap: bool) -> void:
    ic.print("post_upgrade_")

    global message
    message = "post_upgrade_"

    # Files written before the upgrade are back when the hook runs, and
    # what the hook writes stays.
    global kept_file_seen_by_post_upgrade
    try:
        with open("/kept.txt") as f:
            kept_file_seen_by_post_upgrade = f.read()
    except OSError as e:
        kept_file_seen_by_post_upgrade = f"not there: {e}"
    with open("/rewritten.txt", "w") as f:
        f.write("written by post_upgrade")

    if should_trap:
        ic.trap("post_upgrade_ trapped")


@update
def write_files() -> void:
    for path in ("/kept.txt", "/rewritten.txt"):
        with open(path, "w") as f:
            f.write("written before the upgrade")


@query
def get_kept_file_seen_by_post_upgrade() -> str:
    return kept_file_seen_by_post_upgrade


@query
def read_file(path: str) -> str:
    with open(path) as f:
        return f.read()
