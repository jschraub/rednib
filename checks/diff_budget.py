"""Measure large persisted reviews through an optimized RedNib PTY."""
import argparse
import fcntl
import struct
import termios
import json
import os
import signal
from pathlib import Path
import sqlite3
import tempfile
import time
from contextlib import nullcontext

from inbox_budget import elapsed, reviews, stats
from terminal import DOWN, UP, completed, session, step


def seed(binary, home, split):
    with session([binary,"--demo"],home) as (fd,_,_):
        for key in (b"\r",DOWN,b"n",b"a",b"\x13"):
            step(fd,key)
        os.write(fd,b"q")
    path=next(home.rglob("reviews.sqlite"))
    with sqlite3.connect(path) as db:
        source,work=map(json.loads,db.execute("SELECT source,work FROM reviews WHERE id=1").fetchone())
        note=work["items"][0]
        source["files"]=[]
        work["items"]=[]
        for file in range(200):
            name=f"src/module{file:03}.rs"
            lines=[dict(before=None, after=i+1, hunk=1, text=f"let value_{i:03} = {file};",
                        aligned=i, peer=None) for i in range(100)]
            source["files"].append(dict(path=name,lines=lines))
            for line in ([36,64,90] if file%2==0 else [37,65]):
                location=dict(note["original"],path=name,first=line,last=line,source=lines[line-1]["text"])
                work["items"].append(dict(note,original=location,text=f"Check module {file} at {line}"))
        assert len(work["items"])==500
        work["view"]["split"]=work["view"]["options"]["split"]=split
        db.execute("UPDATE reviews SET source=?,work=? WHERE id=1",(json.dumps(source),json.dumps(work)))
    db.close()


def peak_kib(process):
    status = Path(f"/proc/{process.pid}/status").read_text()
    return int(next(row.split()[1] for row in status.splitlines() if row.startswith("VmHWM:")))


def sample(binary,directory,width,height,loaded,count):
    times={k:[] for k in ("movement","bytes","typing","scroll","resize")}
    background=[]
    def load():
        return reviews(binary,directory,observe=lambda p: background.append(peak_kib(p))) if loaded else nullcontext()
    with tempfile.TemporaryDirectory(dir=directory) as root:
        home=Path(root)
        seed(binary,home,width==180)
        with session([binary,"resume","1"],home,width,height=height) as (fd,process,initial):
            if width==180 and b"Before" not in initial:
                initial+=step(fd,b"D")
            assert b"value_001" in initial and (b"Before" in initial)==(width==180), initial[:600]
            for key in (DOWN,UP):
                step(fd,key)
            def measure(kind,key,*markers):
                start=time.perf_counter_ns()
                data=completed(fd,step(fd,key),lambda frame: all(m in frame for m in markers))
                times[kind].append(elapsed(start))
                return data
            for i in range(count):
                with load():
                    selected,other=(b"value_002",b"value_001") if i%2==0 else (b"value_001",b"value_002")
                    frame=measure("movement",DOWN if i%2==0 else UP,b"66;66;66m"+selected)
                    assert b"39;48;2;66;66;66m"+selected in frame and b"39;49m"+other in frame,frame
                    times["bytes"].append(len(frame))
            # Alternate across the first viewport boundary. Every measured
            # action must move the viewport, even if an autosave also repaints.
            boundary=31 if width==120 else 48
            for line in range(2+count%2,boundary):
                completed(fd,step(fd,DOWN),lambda frame: f"66;66;66mvalue_{line:03}".encode() in frame)
            for i in range(count):
                with load():
                    marker=f"66;66;66mvalue_{boundary-i%2:03}".encode()
                    frame=measure("scroll",DOWN if i%2==0 else UP,marker)
                    assert len(frame)>600,frame[:100]
            for i in range(count):
                with load():
                    size=struct.pack("HHHH",height,width-2+2*(i%2),0,0)
                    start=time.perf_counter_ns()
                    fcntl.ioctl(fd,termios.TIOCSWINSZ,size)
                    # session() starts a new session without a controlling tty.
                    process.send_signal(signal.SIGWINCH)
                    completed(fd,b"",lambda frame: marker in frame)
                    times["resize"].append(elapsed(start))
            step(fd,b"n")
            typed=bytearray()
            for i in range(count):
                with load():
                    key=bytes([97+i%26])
                    typed.extend(key)
                    measure("typing",key,key,"▏".encode())
            step(fd,b"\x13")
            peak=peak_kib(process)
            os.write(fd,b"q")
        with sqlite3.connect(next(home.rglob("reviews.sqlite"))) as db:
            latest=json.loads(db.execute("SELECT work FROM reviews WHERE id=1").fetchone()[0])
            assert len(latest["items"])==501 and latest["items"][-1]["text"]==typed.decode()
        db.close()
    return {**{k:stats(v) for k,v in times.items()},"peak_kib":peak,
            "simulation_peak_kib":max(background,default=None)}


if __name__=="__main__":
    parser=argparse.ArgumentParser()
    parser.add_argument("binary",type=Path)
    parser.add_argument("--samples",type=int,default=100)
    args=parser.parse_args()
    if args.samples <= 0:
        parser.error("expected a positive sample count")
    misses=[]
    for width,height in [(120,36),(180,54)]:
        for loaded in [False,True]:
            result=sample(args.binary.resolve(),Path.home(),width,height,loaded,args.samples)
            print(width,height,loaded,json.dumps(result),flush=True)
            for metric in ("movement","typing","scroll","resize"):
                if result[metric]["p95"]>16 or result[metric]["maximum"]>100:
                    misses.append((width,loaded,metric))
            if result["bytes"]["p95"]>1024 or result["peak_kib"]>256*1024:
                misses.append((width,loaded,"output or RSS"))
    if misses:
        raise SystemExit(f"Outside budget: {misses}")
