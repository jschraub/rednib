"""Disposable, local Git experiments for #17. Never accepts a source repository."""
import argparse
import ctypes
import errno
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import shutil
import subprocess
import sys
import tempfile
import time


MAC = sys.platform == "darwin"
REF = "refs/heads/main"
METHODS = ("transport", "no-hardlinks", "bytes", "cow", "filtered")


def check(ok, message):
    if not ok:
        raise RuntimeError(message)


def run(*args, cwd=None, data=None, **extra):
    return subprocess.run(args, cwd=cwd, input=data, env={**ENV, **extra},
                          capture_output=True, check=True).stdout.strip()


def git(repo, *args, **kwargs):
    return run("git", "-C", repo, *args, **kwargs)


def timed(fn):
    start = time.monotonic_ns()
    fn()
    return round((time.monotonic_ns() - start) / 1e6, 2)


def manifest(root):
    return {str(p.relative_to(root)): (p.stat().st_mode, p.stat().st_mtime_ns,
                                        p.stat().st_ino, p.stat().st_nlink,
                                        hashlib.sha256(p.read_bytes()).digest())
            for p in root.rglob("*") if p.is_file()}


def fixture(src, shape):
    run("git", "init", "-q", "-b", "main", src)
    files = src / "data"
    files.mkdir()
    rng = random.Random(17)
    if shape == "large":
        # Keep the same probe path as the smaller fixtures. Spread the rest
        # over modules to avoid benchmarking one enormous flat directory.
        for module in range(128):
            (files / f"module{module:03}").mkdir()
        for rev in range(32):
            for module in range(128):
                folder = files / f"module{module:03}"
                for n in (range(120) if not rev else [rev % 120]):
                    path = folder / f"source{n:03}.rs"
                    if module == 0 and n == 0:
                        path = files / "file0000"
                    path.write_text("".join(
                        f"pub const VALUE_{j}: u64 = {rng.getrandbits(60)};\n"
                        for j in range(192)))
                if not rev or module % 16 == rev % 16:
                    for n in (range(8) if not rev else [rev % 8]):
                        (folder / f"asset{n}.bin").write_bytes(rng.randbytes(896 * 1024))
            git(src, "add", "data")
            git(src, "commit", "-qm", f"revision {rev}")
    else:
        small_history(src, files, shape, rng)
    git(src, "repack", "-ad")
    git(src, "prune-packed")
    git(src, "config", "uploadpack.allowFilter", "true")
    git(src, "config", "uploadpack.allowAnySHA1InWant", "true")
    return git(src, "rev-parse", "HEAD").decode()


def small_history(src, files, shape, rng):
    count = 1024 if shape == "text" else 128
    for rev in range(4):
        for i in range(0, count, 1 if not rev else 8):
            path = files / f"file{i:04}"
            if shape == "text":
                path.write_text("".join(
                    f"pub const VALUE_{n}: u64 = {rng.getrandbits(60)};\n"
                    for n in range(192)))
            else:
                path.write_bytes(rng.randbytes(256 * 1024))
        git(src, "add", "data")
        git(src, "commit", "-qm", f"revision {rev}")


def clone_file(src, dst):
    if MAC:
        lib = ctypes.CDLL(None, use_errno=True)
        if lib.clonefile(os.fsencode(src), os.fsencode(dst), 0):
            code = ctypes.get_errno()
            raise OSError(code, os.strerror(code))
    else:
        import fcntl
        with src.open("rb") as old, dst.open("xb") as new:
            fcntl.ioctl(new, 0x40049409, old.fileno())  # FICLONE
        shutil.copymode(src, dst)


def byte_copy(src, dst):
    with src.open("rb") as old, dst.open("xb") as new:
        shutil.copyfileobj(old, new)
    shutil.copymode(src, dst)


def space(root):
    """Data extents only. Exclude metadata and inline data from the Linux total."""
    files = [p for p in root.rglob("*") if p.is_file()]
    result = {"files": len(files), "logical": sum(p.stat().st_size for p in files)}
    if MAC:
        result["allocated_not_exclusive"] = sum(p.stat().st_blocks * 512 for p in files)
        return result
    def flush(p):
        with p.open("rb") as f:
            os.fsync(f.fileno())
    if len(files) > 10000:
        from concurrent.futures import ThreadPoolExecutor
        with ThreadPoolExecutor(max_workers=16) as pool:
            list(pool.map(flush, files))
    else:
        for p in files:
            flush(p)
    for i in range(0, len(files), 128):
        report = run("filefrag", "-v", *files[i:i + 128])
        check(b"encoded" not in report and b"delalloc" not in report,
              "compressed or pending extents: reject physical comparison")
    row = run("btrfs", "filesystem", "du", "--raw", "-s", root).splitlines()[-1]
    total, exclusive, shared = map(int, row.split()[:3])
    return dict(result, referenced=total, exclusive=exclusive, set_shared=shared)


def seed(src, dest, method, pin, **trace):
    if method in ("bytes", "cow"):
        # The fixture is quiescent and has only the allowlisted history.
        run("git", "init", "-q", "--bare", "-b", "main", dest)
        for old in (src / ".git/objects/pack").iterdir():
            if old.suffix in (".idx", ".pack"):
                (clone_file if method == "cow" else byte_copy)(
                    old, dest / "objects/pack" / old.name)
        git(dest, "update-ref", REF, pin)
        return
    flags = ["--no-hardlinks"] if method == "no-hardlinks" else ["--no-local"]
    if method == "filtered":
        flags.append("--filter=blob:none")
    run("git", "clone", "-q", "--bare", "--single-branch", "--no-tags",
        "-b", "main", *flags, src, dest, **trace)


def verify(dest, pin):
    check(git(dest, "for-each-ref", "--format=%(refname) %(objectname)") ==
          f"{REF} {pin}".encode(), "wrong ref set or tip")
    check(not (dest / "objects/info/alternates").exists(), "borrowed objects")
    check(not list(dest.glob("objects/pack/*.promisor")), "promisor pack")
    check(b"promisor" not in git(dest, "config", "--local", "--list").lower(),
          "promisor config")
    check(all(p.stat().st_nlink == 1 for p in (dest / "objects").rglob("*")
              if p.is_file()), "linked object")
    git(dest, "fsck", "--full", "--strict")
    ids = git(dest, "rev-list", "--objects", "--no-object-names", pin)
    present = git(dest, "cat-file", "--batch-all-objects", "--batch-check=%(objectname)")
    check(set(ids.splitlines()) == set(present.splitlines()), "unexpected or missing objects")
    # Stream all reachable content without retaining blobs in Python.
    subprocess.run(["git", "-C", dest, "cat-file", "--batch"], input=ids+b"\n",
                   stdout=subprocess.DEVNULL, env=ENV, check=True)
    git(dest, "diff", "--stat", pin+"~3", pin)
    git(dest, "show", pin+":data/file0000")


def pack_bytes(dest):
    return sum(p.stat().st_size for p in dest.glob("objects/pack/*.pack"))


def hydrate(dest, absent, **trace):
    git(dest, "-c", "fetch.unpackLimit=1", "fetch", "-q", "--no-tags",
        "--no-write-fetch-head", "--no-auto-maintenance", "--stdin", "origin",
        data=b"\n".join(absent)+b"\n", **trace)


def missing(dest, pin):
    objects = git(dest, "rev-list", "--objects", "--missing=print", "--no-object-names", pin)
    return [s[1:] for s in objects.splitlines() if s.startswith(b"?")]


def review_file(dest, pin, **trace):
    # The last revision rewrites file 031 in every module.
    return git(dest, "show", f"{pin}:data/module000/source031.rs", **trace)


def check_transfer(src, method, pin, result):
    # Check the pack-size proxy independently so tracing does not inflate timings.
    with tempfile.TemporaryDirectory(dir=src.parent) as tmp:
        dest, capture = Path(tmp)/"cache", Path(tmp)/"received"
        seed(src, dest, method, pin, GIT_TRACE_PACKFILE=str(capture))
        check(capture.stat().st_size == result["pack_received"], "seed payload mismatch")
        if method == "filtered":
            if "file_pack" in result:
                capture.unlink()
                review_file(dest, pin, GIT_TRACE_PACKFILE=str(capture))
                check(capture.stat().st_size == result["file_pack"], "file payload mismatch")
            capture.unlink()
            hydrate(dest, missing(dest, pin), GIT_TRACE_PACKFILE=str(capture))
            check(capture.stat().st_size == result["additional_pack_received"],
                  "hydration payload mismatch")


def trial(src, dest, method, pin, shape):
    result = {"method": method, "seed_ms": timed(lambda: seed(src, dest, method, pin))}
    result["initial"] = space(dest)
    result["pack_received"] = pack_bytes(dest) if method in ("transport","filtered") else 0
    if shape == "large":
        result["file_ms"] = timed(lambda: review_file(dest, pin))
        check(review_file(src, pin) == review_file(dest, pin), "wrong review file")
        result["file_pack"] = pack_bytes(dest) - result["pack_received"] if method=="filtered" else 0
    if method == "filtered":
        absent = missing(dest, pin)
        check(absent, "server ignored filter")
        result["missing"] = len(absent)
        result["hydrate_ms"] = timed(lambda: hydrate(dest, absent))
        check(not missing(dest, pin), "incomplete hydration")
        result["additional_pack_received"] = pack_bytes(dest)-result["pack_received"]-result.get("file_pack",0)
        result["hydrated"] = space(dest)
        # Only the disposable fully hydrated replica is converted to standalone.
        git(dest, "config", "--remove-section", "remote.origin")
        for marker in dest.glob("objects/pack/*.promisor"):
            marker.unlink()
    hidden=src.with_name("unavailable")
    src.rename(hidden)
    try:
        result["verify_ms"] = timed(lambda: verify(dest, pin))
    finally:
        hidden.rename(src)
    result["repack_ms"] = timed(lambda: git(dest, "repack", "-adf"))
    result["repacked"] = space(dest)
    verify(dest, pin)
    return result


def checkout(repo, tree, pin, template=None):
    args = ["--no-checkout"] if template else []
    git(repo, "worktree", "add", "-q", "--detach", *args, tree, pin)
    if template:
        shutil.copytree(template/"data", tree/"data",
                        copy_function=lambda s,d: clone_file(Path(s),Path(d)))
        git(tree, "read-tree", pin)
        git(tree, "update-index", "--refresh")


def check_tree(repo, tree, pin):
    check(git(tree, "rev-parse", "HEAD").decode() == pin, "wrong revision")
    check(git(tree, "rev-parse", "--abbrev-ref", "HEAD") == b"HEAD", "attached")
    check(not git(tree, "status", "--porcelain"), "unexpected worktree change")
    meta = Path(git(tree, "rev-parse", "--absolute-git-dir").decode())
    check(meta.parent == repo/"worktrees" and (meta/"index").is_file(), "wrong metadata")
    return meta


def readers(tree):
    # Mount only source files, never the linked .git or common repository.
    script = """import errno, pathlib
p=pathlib.Path('/review/file0000')
assert p.read_bytes()
for target in (p,p.parent/'new'):
    try: target.write_bytes(b'change')
    except OSError as e:
        if e.errno != errno.EROFS: raise
    else: raise RuntimeError('write succeeded')
"""
    cmd = ["bwrap", "--unshare-all", "--die-with-parent", "--ro-bind", "/usr", "/usr",
           "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib", "/lib64",
           "--ro-bind", tree/"data", "/review", "--chdir", "/review",
           "/usr/bin/python3", "-I", "-B", "-c", script]
    processes = [subprocess.Popen(cmd, env=ENV) for _ in range(3)]
    check([p.wait() for p in processes] == [0]*3, "read-only enforcement failed")


def worktrees(repo, root, pin, method):
    root.mkdir()
    trees = [root/str(i) for i in range(1 if method=="readonly" else 3)]
    result = {"method":method}
    result["first_ms"] = timed(lambda: checkout(repo,trees[0],pin))
    template = trees[0] if method.startswith("cow") else None
    if method == "cow-synced":
        def flush():
            for file in (template/"data").rglob("*"):
                if not file.is_file():
                    continue
                with file.open("rb") as f:
                    os.fsync(f.fileno())
        result["flush_ms"] = timed(flush)
    def extra():
        for tree in trees[1:]:
            checkout(repo, tree, pin, template)
    result["extra_ms"] = timed(extra)
    check(len({check_tree(repo,t,pin) for t in trees})==len(trees),"shared index")
    result["initial"] = space(root)
    if method=="readonly":
        result["readers_ms"] = timed(lambda: readers(trees[0]))
        check_tree(repo,trees[0],pin)
    else:
        paths = [t/"data/file0000" for t in trees]
        check(len({p.stat().st_ino for p in paths})==3,"hardlinked content")
        original = paths[0].read_bytes()
        with paths[1].open("r+b") as f:
            f.write(b"edit")
        git(trees[1],"add","data/file0000")
        check(git(trees[1],"diff","--cached","--name-only")==b"data/file0000","index edit")
        result["edited"] = space(root)
        for i in [0,2]:
            check(paths[i].read_bytes()==original,"sibling changed")
            check_tree(repo,trees[i],pin)
        git(repo,"worktree","remove","--force",trees.pop(1))
        check_tree(repo,trees[0],pin)
    while trees:
        git(repo,"worktree","remove",trees.pop(0))
        for tree in trees:
            check_tree(repo,tree,pin)
    check(not (repo/"worktrees").exists() or not list((repo/"worktrees").iterdir()),
          "worktree metadata left behind")
    root.rmdir()
    return result


def failures(root, src, good, pin):
    # Refuse to replace a working cache with an incomplete pack set.
    stage=root/"rejected"
    seed(src,stage,"bytes",pin)
    next(stage.glob("objects/pack/*.pack")).unlink()
    try:
        verify(stage,pin)
    except subprocess.CalledProcessError:
        shutil.rmtree(stage)
    else:
        raise RuntimeError("incomplete candidate accepted")
    verify(good,pin)
    packet=root/"capabilities"
    server=root/"server"
    seed(src,server,"transport",pin)
    for enabled in ("true","false"):
        packet.unlink(missing_ok=True)
        git(server,"config","uploadpack.allowFilter",enabled)
        git(root,"-c","protocol.version=2","ls-remote",server.as_uri(),
            GIT_TRACE_PACKET=str(packet))
        advertised=any(b"filter" in line.split() for line in packet.read_bytes().splitlines()
                       if b"fetch=" in line)
        check(advertised==(enabled=="true"),"filter preflight failed")
    if not MAC:
        with tempfile.TemporaryDirectory(dir="/tmp/opencode" if Path("/tmp/opencode").is_dir()
                                         else "/tmp") as tmp:
            try:
                clone_file(src/"data/file0000",Path(tmp)/"copy")
            except OSError as e:
                check(e.errno in (errno.EXDEV,errno.EOPNOTSUPP),"unexpected clone error")
            else:
                raise RuntimeError("expected a different filesystem for fallback test")
    # Explicit full-transfer fallback after the simulated user's approval.
    seed(server,stage,"transport",pin)
    verify(stage,pin)
    shutil.rmtree(stage)


def experiment(root, shape, rounds):
    src=root/"source"
    pin=fixture(src,shape)
    original=manifest(src)
    tracked = [p for p in (src/"data").rglob("*") if p.is_file()]
    print(json.dumps(dict(shape=shape,pin=pin,source=space(src/".git/objects"),
                          tracked=len(tracked),checkout_bytes=sum(p.stat().st_size for p in tracked),
                          revisions=int(git(src,"rev-list","--count","HEAD")))),flush=True)
    for rep in range(rounds):
        methods=list(METHODS)
        random.Random(rep).shuffle(methods)
        for method in methods:
            dest=root/f"{method}-{rep}"
            result=trial(src,dest,method,pin,shape)
            if rep == 0 and method in ("transport","filtered"):
                check_transfer(src, method, pin, result)
            print(json.dumps(dict(shape=shape,rep=rep,cache=result)),flush=True)
            check(original==manifest(src),"source mutated")
    good=root/"transport-0"
    failures(root,src,good,pin)
    check(original==manifest(src),"source changed during recovery")
    shutil.rmtree(src)
    for rep in range(rounds):
        for method in METHODS:
            verify(root/f"{method}-{rep}",pin)
        methods=["native","cow"]+([] if MAC else ["cow-synced","readonly"])
        if shape=="large" and not MAC:
            methods.remove("cow-synced")
        random.Random(rep).shuffle(methods)
        for method in methods:
            # Staging an edit adds a blob to the common store even after cleanup.
            # Keep each worktree trial separate from the verified source cache.
            replica=root/"worktree-cache"
            seed(good,replica,"transport",pin)
            result=worktrees(replica,root/"trees",pin,method)
            git(replica,"fsck","--full","--strict")
            check(git(replica,"rev-parse","HEAD").decode()==pin,"changed cache tip")
            shutil.rmtree(replica)
            print(json.dumps(dict(shape=shape,rep=rep,worktrees=result)),flush=True)
    verify(good,pin)
    print(json.dumps(dict(shape=shape,checks="passed")),flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("--scratch",type=Path,required=True)
    parser.add_argument("--rounds",type=int,default=3,choices=range(1,6))
    parser.add_argument("--shape",choices=["text","binary","both","large"],default="both")
    args=parser.parse_args()
    required=16+8*args.rounds if args.shape=="large" else 3
    check(shutil.disk_usage(args.scratch).free>required*1024**3,f"need {required} GiB free")
    with tempfile.TemporaryDirectory(dir=args.scratch.resolve(),prefix="rednib-") as tmp:
        base=Path(tmp)
        ENV=dict(PATH=os.environ["PATH"],HOME=tmp,TMPDIR=tmp,LC_ALL="C",
                 GIT_CONFIG_NOSYSTEM="1",GIT_CONFIG_GLOBAL=os.devnull,
                 GIT_ALLOW_PROTOCOL="file",GIT_TERMINAL_PROMPT="0",
                 GIT_AUTHOR_NAME="Reviewer",GIT_COMMITTER_NAME="Reviewer",
                 GIT_AUTHOR_EMAIL="test@example.invalid",GIT_COMMITTER_EMAIL="test@example.invalid",
                 GIT_AUTHOR_DATE="2020-01-01T00:00:00Z",GIT_COMMITTER_DATE="2020-01-01T00:00:00Z")
        if args.shape=="large":
            ENV.update(GIT_CONFIG_COUNT="2",GIT_CONFIG_KEY_0="gc.auto",GIT_CONFIG_VALUE_0="0",
                       GIT_CONFIG_KEY_1="pack.threads",GIT_CONFIG_VALUE_1="1")
        if not MAC:
            check(run("stat","-f","-c","%T",base)==b"btrfs","use Btrfs scratch space")
            run("chattr","+m",base)
        print(json.dumps(dict(system=platform.system(),kernel=platform.release(),
                              git=run("git","--version").decode(),python=platform.python_version())))
        for shape in ["text","binary"] if args.shape=="both" else [args.shape]:
            with tempfile.TemporaryDirectory(dir=base) as root:
                try:
                    experiment(Path(root),shape,args.rounds)
                except subprocess.CalledProcessError as e:
                    if e.stderr: print(e.stderr.decode(),file=sys.stderr)
                    raise
