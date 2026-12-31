"""Check direct workspace edges and the core's production dependency tree."""
import json
import subprocess

metadata = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--locked", "--format-version", "1"]
))
packages = {p["id"]: p["name"] for p in metadata["packages"]}
edges = {
    node["id"]: {
        dep["pkg"] for dep in node["deps"]
        if any(kind["kind"] != "dev" for kind in dep["dep_kinds"])
    }
    for node in metadata["resolve"]["nodes"]
}
allowed = {
    "rednib-core": set(),
    "rednib-app": {"rednib-core"},
    "rednib-infra": {"rednib-app", "rednib-core"},
    "rednib": {"rednib-app", "rednib-core", "rednib-infra"},
}
for member in metadata["workspace_members"]:
    name = packages[member]
    deps = {packages[d] for d in edges[member] if d in metadata["workspace_members"]}
    assert deps <= allowed[name], (name, deps - allowed[name])
    if name == "rednib-core":
        pending, seen = edges[member].copy(), set()
        while pending:
            dep = pending.pop()
            seen.add(dep)
            assert packages[dep] not in {
                "ratatui", "ratatui-core", "crossterm", "tokio", "reqwest",
                "rusqlite", "libsqlite3-sys", "hyper", "mio", "socket2"
            }, packages[dep]
            pending.update(edges[dep] - seen)
