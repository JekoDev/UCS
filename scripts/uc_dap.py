"""Local UC Python debug adapter. Run with python -I -S, see DEBUGGING.md."""
import argparse
import bisect
import json
import math
import operator
import os
from pathlib import Path
import re
import reprlib
import subprocess
import sys
import threading

WIRE = sys.stdout.buffer
WRITE = threading.Lock()
SEQ = 0


def send(kind, **fields):
    global SEQ
    with WRITE:
        SEQ += 1
        data = json.dumps(dict(type=kind, seq=SEQ, **fields)).encode()
        WIRE.write(b"Content-Length: %d\r\n\r\n" % len(data) + data)
        WIRE.flush()


def event(name, **body):
    send("event", event=name, body=body)


def read_request(limit=1024 * 1024):
    length = None
    for _ in range(16):
        line = sys.stdin.buffer.readline(4096)
        if not line:
            return None
        if line == b"\r\n":
            if length is None or not 0 < length <= limit:
                raise ValueError("Invalid DAP message length")
            return json.loads(sys.stdin.buffer.read(length))
        if line.lower().startswith(b"content-length:"):
            length = int(line.split(b":", 1)[1])
    raise ValueError("Too many DAP headers")


def starts(data):
    return [0] + [i + 1 for i, b in enumerate(data) if b == 10]


def key(path):
    return os.path.normcase(os.path.abspath(path))


class Snapshot:
    @classmethod
    def from_compiler(cls, path, compiler, test):
        args = [compiler, "debug-map", path, "--target", "python"]
        if test:
            args.extend(["--test", test])
        result = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
        if result.returncode:
            raise ValueError(result.stderr.decode("utf8", "replace")[:4096] or "Compilation failed")
        return cls(path, json.loads(result.stdout))

    def __init__(self, path, data):
        if data["version"] != 1 or data["target"] != "python":
            raise ValueError("Unsupported compiler snapshot")
        self.sources = []
        self.texts = {}
        bases, files = [], []
        base = 0
        for index, unit in enumerate(data["sources"], 1):
            source = dict(name=Path(unit["path"]).name, path=str(path.parent / unit["path"]),
                          sourceReference=index)
            self.sources.append(source)
            self.texts[index] = unit["text"]
            raw = unit["text"].encode()
            bases.append(base)
            files.append((source, raw, starts(raw)))
            base += len(raw) + 1
        program = data["program"]
        self.native = dict(name="generated.py", sourceReference=len(files) + 1)
        self.texts[self.native["sourceReference"]] = program
        native_lines = starts(program.encode())
        self.locations = {}
        # Compute UTF-16 columns incrementally even for very long single-line sources.
        previous, cursor, col = None, 0, 0
        for generated, offset in sorted(data["marks"], key=lambda pair: pair[1]):
            native = bisect.bisect_right(native_lines, generated)
            if native_lines[native - 1] != generated:
                raise ValueError("Invalid generated offset")
            i = bisect.bisect_right(bases, offset) - 1
            source, raw, rows = files[i]
            offset -= bases[i]
            row = bisect.bisect_right(rows, offset) - 1
            if previous != (i, row):
                previous, cursor, col = (i, row), rows[row], 0
            col += len(raw[cursor:offset].decode().encode("utf-16-le")) // 2
            cursor = offset
            self.locations[native] = source, row, col
        self.code = compile(program, "<uc-python>", "exec")
        self.executable = set()
        for code in self.code.co_consts:
            if hasattr(code, "co_name") and code.co_name.startswith("_uc_fn_"):
                for _, _, line in code.co_lines():
                    if line in self.locations and line != code.co_firstlineno:
                        self.executable.add(line)


def locals_for(frame):
    values = {}
    for symbol, value in frame.f_locals.items():
        match = re.fullmatch(r"_uc_local_([a-f0-9]{16})_(.+)", symbol)
        if match:
            name = match[2]
            values.setdefault(name, []).append((match[1], value))
    return {name if len(items) == 1 else f"{name} [{identity}]": value
            for name, items in values.items() for identity, value in items}


OPS = {"==": operator.eq, "!=": operator.ne, "<": operator.lt, ">": operator.gt,
       "<=": operator.le, ">=": operator.ge}


def condition(text):
    if not text:
        return None
    match = re.fullmatch(r"\s*([a-zA-Z_]\w*)\s*(==|!=|<=|>=|<|>)\s*(.+)", text)
    if not match or len(text) > 1024:
        raise ValueError("Expected a comparison such as count >= 3")
    try:
        value = json.loads(match[3])
    except (ValueError, RecursionError):
        raise ValueError("Expected a JSON string, number or boolean") from None
    if type(value) not in (str, bool, int, float) or (type(value) is float and not math.isfinite(value)):
        raise ValueError("Expected a finite scalar literal")
    if type(value) in (str, bool) and match[2] not in ("==", "!="):
        raise ValueError("Only equality and inequality are supported for strings and booleans")
    return match[1], OPS[match[2]], value


def matches(frame, predicate):
    if predicate is None:
        return True
    name, compare, expected = predicate
    actual = locals_for(frame).get(name)
    return type(actual) is type(expected) and compare(actual, expected)


class Output:
    def __init__(self):
        self.remaining = 256 * 1024
        self.messages = 2048

    def write(self, text):
        if text and self.remaining and self.messages:
            part = text[:self.remaining]
            self.remaining -= len(part)
            self.messages -= 1
            event("output", category="stdout", output=part)
            if not self.remaining or not self.messages:
                event("output", category="stderr", output="\n[debug output limit reached]\n")
        return len(text)

    def flush(self):
        pass


class Cancelled(BaseException):
    pass


class Adapter:
    def __init__(self, snapshot):
        self.snap = snapshot
        self.lock = threading.Condition()
        self.state = "new"
        self.line = self.column = 1
        self.breaks = {}
        self.frames = {}
        self.next_id = 1
        self.mode = "continue"
        self.depth = 0
        self.exceptions = False
        self.last_error = None

    def set_breaks(self, args):
        src = args["source"]
        ref = src.get("sourceReference")
        source = next((s for s in self.snap.sources if
                       (s["sourceReference"] == ref if ref else key(s["path"]) == key(src.get("path", "")))), None)
        candidates = sorted(n for n in self.snap.executable if self.snap.locations[n][0] == source)
        for n in candidates:
            self.breaks.pop(n, None)
        results = []
        for point in args.get("breakpoints", []):
            row = point["line"] - self.line
            col = point.get("column", self.column) - self.column
            matches = [n for n in candidates if self.snap.locations[n][1] == row and self.snap.locations[n][2] >= col]
            if not matches or any(point.get(k) for k in ("logMessage", "hitCondition")):
                results.append(dict(verified=False, message="Expected an executable UC statement without log or hit count"))
                continue
            n = matches[0]
            try:
                predicate = condition(point.get("condition"))
            except ValueError as error:
                results.append(dict(verified=False, message=str(error)))
                continue
            self.breaks.setdefault(n, []).append(predicate)
            results.append(dict(verified=True, source=source, line=point["line"],
                                column=self.snap.locations[n][2] + self.column))
        return dict(breakpoints=results)

    def trace(self, frame, kind, arg):
        if frame.f_code.co_filename != "<uc-python>" or not frame.f_code.co_name.startswith("_uc_fn_"):
            return None
        if self.state == "cancelled":
            raise Cancelled()
        if kind not in ("line", "exception"):
            return self.trace
        n = frame.f_lineno
        if n not in self.snap.executable:
            return self.trace
        with self.lock:
            if self.state == "cancelled":
                raise Cancelled()
            if kind == "exception":
                if not self.exceptions or self.last_error is arg[1]:
                    return self.trace
                self.last_error = arg[1]
                reason = "exception"
            elif n in self.breaks and any(matches(frame, p) for p in self.breaks[n]):
                reason = "breakpoint"
            elif self.mode == "continue":
                return self.trace
            else:
                reason = self.mode if self.mode in ("entry", "pause") else "step"
            stack = []
            caller = frame
            while caller:
                if caller.f_code.co_filename == "<uc-python>" and caller.f_lineno in self.snap.executable:
                    stack.append(caller)
                caller = caller.f_back
            if reason == "step" and ((self.mode == "next" and len(stack) > self.depth)
                                     or (self.mode == "stepOut" and len(stack) >= self.depth)):
                return self.trace
            self.depth = len(stack)
            self.frames = dict(enumerate(stack, self.next_id))
            self.next_id += len(stack)
            self.state = "stopped"
            event("stopped", reason=reason, threadId=1, allThreadsStopped=True,
                  **({"text": str(self.last_error)} if reason == "exception" else {}))
            self.lock.wait_for(lambda: self.state != "stopped")
            if self.state == "cancelled":
                raise Cancelled()
        return self.trace

    def run(self):
        exit_code = 0
        try:
            sys.settrace(self.trace)
            exec(self.snap.code, {"__name__": "__main__"})
        except Cancelled:
            exit_code = 130
        except BaseException as error:
            event("output", category="stderr", output=f"{type(error).__name__}: {error}\n")
            exit_code = 1
        finally:
            sys.settrace(None)
            with self.lock:
                self.state = "done"
                self.frames.clear()
                self.last_error = None
                event("exited", exitCode=exit_code)
                event("terminated")

    def request(self, req):
        cmd = req["command"]
        args = req.get("arguments") or {}

        def reply(**body):
            send("response", request_seq=req["seq"], command=cmd, success=True, body=body)

        with self.lock:
            if cmd in ("disconnect", "terminate"):
                reply()
                if self.state != "done":
                    self.state = "cancelled"
                    self.lock.notify_all()
                return False
            if cmd == "initialize" and self.state == "new":
                if args.get("pathFormat", "path") != "path":
                    raise ValueError("Only filesystem paths are supported")
                self.line = int(args.get("linesStartAt1", True))
                self.column = int(args.get("columnsStartAt1", True))
                self.state = "initialized"
                reply(supportsConfigurationDoneRequest=True, supportsTerminateRequest=True,
                      supportsConditionalBreakpoints=True,
                      supportsLoadedSourcesRequest=True, supportsEvaluateForHovers=True,
                      exceptionBreakpointFilters=[dict(filter="all", label="UC runtime errors", default=False)])
            elif cmd == "launch" and self.state == "initialized":
                self.mode = "entry" if args.get("stopOnEntry") else "continue"
                self.state = "configuring"
                reply()
                event("initialized")
            elif cmd == "configurationDone" and self.state == "configuring":
                self.state = "running"
                reply()
                self.worker = threading.Thread(target=self.run, daemon=True)
                self.worker.start()
            elif cmd == "threads":
                reply(threads=[dict(id=1, name="UC Python")])
            elif cmd == "loadedSources":
                reply(sources=[*self.snap.sources, self.snap.native])
            elif cmd == "source":
                ref = args.get("sourceReference") or args["source"]["sourceReference"]
                reply(content=self.snap.texts[ref], mimeType="text/plain")
            elif cmd == "setBreakpoints":
                reply(**self.set_breaks(args))
            elif cmd == "setExceptionBreakpoints":
                self.exceptions = "all" in args["filters"]
                reply()
            elif cmd == "pause" and self.state == "running":
                self.mode = "pause"
                reply()
            elif self.state != "stopped":
                raise ValueError("Request unavailable in the current debug state")
            elif cmd == "stackTrace":
                frames = []
                for identity, frame in self.frames.items():
                    source, row, col = self.snap.locations[frame.f_lineno]
                    frames.append(dict(id=identity, name=frame.f_code.co_name.split("_", 4)[-1],
                                       source=source, line=row + self.line, column=col + self.column))
                start = args.get("startFrame", 0)
                reply(stackFrames=frames[start:start + (args.get("levels") or len(frames))], totalFrames=len(frames))
            elif cmd == "scopes":
                identity = args["frameId"]
                if identity not in self.frames:
                    raise ValueError("Expired frame")
                reply(scopes=[dict(name="Locals", variablesReference=identity, expensive=False)])
            elif cmd == "variables":
                values = locals_for(self.frames[args["variablesReference"]])
                reply(variables=[dict(name=k, value=reprlib.repr(v), variablesReference=0)
                                 for k, v in values.items()])
            elif cmd == "evaluate":
                values = locals_for(self.frames[args.get("frameId", next(iter(self.frames)))])
                if args["expression"] not in values:
                    raise ValueError("Only an existing local name can be inspected")
                reply(result=reprlib.repr(values[args["expression"]]), variablesReference=0)
            elif cmd in ("stepIn", "next", "stepOut", "continue"):
                self.mode = cmd
                self.frames.clear()
                self.state = "running"
                reply(**({"allThreadsContinued": True} if cmd == "continue" else {}))
                self.lock.notify_all()
            else:
                raise ValueError("Unsupported request")
        return True

    def serve(self):
        sys.stdout = Output()
        try:
            while req := read_request():
                if req.get("type") != "request":
                    continue
                try:
                    if not self.request(req):
                        break
                except (KeyError, ValueError, TypeError) as error:
                    send("response", command=req.get("command"), request_seq=req.get("seq"),
                         success=False, message=str(error))
        finally:
            with self.lock:
                if self.state != "done":
                    self.state = "cancelled"
                    self.lock.notify_all()
            if hasattr(self, "worker"):
                self.worker.join(timeout=2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--test")
    parser.add_argument("input", type=Path)
    options = parser.parse_args()
    try:
        snapshot = Snapshot.from_compiler(options.input.absolute(), options.compiler.resolve(strict=True), options.test)
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        parser.exit(1, str(error) + "\n")
    Adapter(snapshot).serve()
elif __name__ == "uc_studio_embedded":
    # This entry point runs only in the adapter embedded by the desktop host.
    # The initial frame is produced by Rust, never by the DAP client.
    snapshot = read_request(16 * 1024 * 1024)
    Adapter(Snapshot(Path(snapshot["root"]) / "uc.project", snapshot)).serve()
