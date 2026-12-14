"""Black-box protocol tests using an explicitly selected local UC compiler."""
import json
from pathlib import Path
import queue
import subprocess
import sys
import tempfile
import threading
import unittest

COMPILER = Path(sys.argv.pop(1)).resolve(strict=True)
SCRIPT = Path(__file__).with_name("uc_dap.py")


class DebugTest(unittest.TestCase):
    def start(self, path, *args, zero=False, snapshot=None):
        command = [SCRIPT, "--compiler", COMPILER, path, *args]
        if snapshot is not None:
            command = ["-c", "__name__ = 'uc_studio_embedded'\n" + SCRIPT.read_text(encoding="utf8")]
        process = subprocess.Popen([sys.executable, "-I", "-S", *command],
                                   stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.process = process
        self.addCleanup(self.close)
        self.messages = queue.Queue()
        self.seq = 0
        if snapshot is not None:
            data = json.dumps(snapshot).encode()
            process.stdin.write(b"Content-Length: %d\r\n\r\n" % len(data) + data)
            process.stdin.flush()

        def receive():
            while line := process.stdout.readline():
                length = int(line.split(b":")[1])
                assert process.stdout.readline() == b"\r\n"
                self.messages.put(json.loads(process.stdout.read(length)))
            self.messages.put(None)

        self.reader = threading.Thread(target=receive, daemon=True)
        self.reader.start()
        self.request("initialize", linesStartAt1=not zero, columnsStartAt1=not zero)
        self.request("launch", stopOnEntry=True)
        self.event("initialized")

    def close(self):
        self.process.stdin.close()
        try:
            self.process.wait(timeout=4)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
            self.fail("Adapter failed to stop")
        finally:
            self.reader.join(2)
            self.process.stdout.close()
        self.assertEqual(self.process.returncode, 0)

    def recv(self):
        msg = self.messages.get(timeout=10)
        self.assertIsNotNone(msg, "Adapter closed before responding")
        return msg

    def request(self, cmd, ok=True, **args):
        self.seq += 1
        data = json.dumps(dict(type="request", seq=self.seq, command=cmd, arguments=args)).encode()
        self.process.stdin.write(b"Content-Length: %d\r\n\r\n" % len(data) + data)
        self.process.stdin.flush()
        msg = self.recv()
        self.assertEqual(msg.get("request_seq"), self.seq, msg)
        self.assertEqual(msg["success"], ok, msg)
        return msg.get("body", {})

    def event(self, name):
        msg = self.recv()
        self.assertEqual(msg.get("event"), name, msg)
        return msg["body"]

    def stopped(self, reason):
        self.assertEqual(self.event("stopped")["reason"], reason)
        return self.request("stackTrace", threadId=1)["stackFrames"]

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_project_steps_and_breakpoints(self):
        project = self.root / "uc.project"
        project.write_text("UC-PROJECT 3\ntarget=python\nsourceRoot=src\noutput=build\nsplit=function\n")
        src = self.root / "src"
        src.mkdir()
        (src / "main.uc").write_text('import "src/lib.uc";\nfn main() {\n let x = 7;\n helper(x);\n helper(8);\n print(x);\n}\n')
        lib = src / "lib.uc"
        original = "export fn helper(y: Int) {\r\n /* 🌱 */ let twice = y + y;\r\n assert(twice > 0);\r\n}\r\n"
        lib.write_bytes(original.encode())
        self.start(project)
        sources = self.request("loadedSources")["sources"]
        self.assertIn("_uc_fn_", self.request("source", sourceReference=sources[-1]["sourceReference"])["content"])
        lib.write_text("changed")
        points = self.request("setBreakpoints", source={"path": str(lib)},
                              breakpoints=[dict(line=1), dict(line=2)])["breakpoints"]
        self.assertFalse(points[0]["verified"])
        self.assertTrue(points[1]["verified"])
        self.assertEqual(points[1]["column"], 11)
        self.request("configurationDone")
        self.assertEqual(self.stopped("entry")[0]["line"], 3)
        self.request("next", threadId=1)
        main = self.stopped("step")[0]
        self.assertEqual(main["line"], 4)
        ref = self.request("scopes", frameId=main["id"])["scopes"][0]["variablesReference"]
        self.assertEqual(self.request("variables", variablesReference=ref)["variables"][0]["value"], "7")
        self.request("evaluate", expression="x + 1", ok=False)
        self.request("continue", threadId=1)
        frames = self.stopped("breakpoint")
        self.assertEqual([f["name"] for f in frames], ["helper", "main"])
        self.assertEqual(self.request("source", sourceReference=frames[0]["source"]["sourceReference"])["content"], original)
        self.request("variables", variablesReference=ref, ok=False)
        self.request("setBreakpoints", source={"path": str(lib)}, breakpoints=[])
        self.request("next", threadId=1)
        self.assertEqual(self.stopped("step")[0]["line"], 3)
        self.assertEqual(self.request("evaluate", expression="twice")["result"], "14")
        self.request("stepOut", threadId=1)
        self.assertEqual(self.stopped("step")[0]["line"], 5)
        self.request("stepIn", threadId=1)
        self.assertEqual(self.stopped("step")[0]["name"], "helper")
        self.request("stepOut", threadId=1)
        self.assertEqual(self.stopped("step")[0]["line"], 6)
        self.request("continue", threadId=1)
        self.assertEqual(self.event("output")["output"], "7")
        self.assertEqual(self.event("output")["output"], "\n")
        self.assertEqual(self.event("exited")["exitCode"], 0)
        self.event("terminated")
        self.request("disconnect")

    def test_exception_in_selected_test(self):
        path = self.root / "case.uc"
        path.write_text('fn main() {}\n@test fn bad() { assert(false, "expected"); }\n')
        self.start(path, "--test", "bad")
        self.request("setExceptionBreakpoints", filters=["all"])
        self.request("configurationDone")
        self.stopped("entry")
        self.request("continue")
        self.assertEqual(self.stopped("exception")[0]["line"], 2)
        self.request("continue")
        self.assertIn("expected", self.event("output")["output"])
        self.assertEqual(self.event("exited")["exitCode"], 1)
        self.event("terminated")

    def test_conditional_and_zero_based_columns(self):
        path = self.root / "check.uc"
        path.write_text("fn main() { call(1); call(2); }\nfn call(v: Int) { let a = v; assert(a > 0); }")
        self.start(path, zero=True)
        line = path.read_text().splitlines()[1]
        col = line.index("assert")
        points = self.request("setBreakpoints", source={"path": str(path)}, breakpoints=[
            dict(line=1, column=col, condition="a == 2"),
            dict(line=1, column=col, condition="a == true"),
            dict(line=1, column=col, condition="a == print(1)"),
            dict(line=1, column=col, condition="a == []"),
        ])["breakpoints"]
        self.assertEqual([p["verified"] for p in points], [True, True, False, False])
        self.request("configurationDone")
        self.stopped("entry")
        self.request("continue")
        stopped = self.stopped("breakpoint")[0]
        self.assertEqual((stopped["line"], stopped["column"]), (1, col))
        self.assertEqual(self.request("evaluate", expression="a")["result"], "2")
        self.request("continue")
        self.assertEqual(self.event("exited")["exitCode"], 0)
        self.event("terminated")

    def test_embedded_snapshot_does_not_reload_changed_files(self):
        path = self.root / "main.uc"
        path.write_text('fn main() { print("draft"); }')
        data = json.loads(subprocess.check_output([COMPILER, "debug-map", path]))
        data["root"] = str(self.root)
        path.write_text('fn main() { print("disk"); }')
        self.start(path, snapshot=data)
        self.request("configurationDone")
        frame = self.stopped("entry")[0]
        self.assertEqual(Path(frame["source"]["path"]), path)
        self.request("continue")
        self.assertEqual(self.event("output")["output"], "draft")
        self.assertEqual(self.event("output")["output"], "\n")
        self.assertEqual(self.event("exited")["exitCode"], 0)
        self.event("terminated")

    def test_pause_and_stop(self):
        path = self.root / "loop.uc"
        path.write_text("fn main() { while (true) { let x = 1; } }")
        self.start(path)
        self.request("configurationDone")
        self.stopped("entry")
        self.request("continue")
        self.request("pause")
        self.stopped("pause")
        self.request("continue")
        self.request("terminate")
        self.assertEqual(self.event("exited")["exitCode"], 130)
        self.event("terminated")


if __name__ == "__main__":
    unittest.main()
