"""Build this checkout and verify direct execution. No global installation."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
STUDIO = ROOT / "apps" / "uc-studio"


def run(*args, cwd=ROOT, capture=False):
    return subprocess.run(args, cwd=cwd, check=True, stdout=subprocess.PIPE if capture else None,
                          text=True, encoding="utf-8").stdout


def setup(studio):
    cargo = shutil.which("cargo")
    if not cargo:
        raise SystemExit("Install Rust 1.85+ with Cargo and a native linker, then retry.")
    output = run(cargo, "build", "--locked", "--release", "-p", "uc",
                 "--message-format=json-render-diagnostics", capture=True)
    binaries = [m["executable"] for m in map(json.loads, output.splitlines())
                if m.get("reason") == "compiler-artifact" and m["target"]["name"] == "uc"
                and m.get("executable")]
    if len(binaries) != 1:
        raise SystemExit("Cargo did not report one UC executable. Check your build target.")
    uc = Path(binaries[0]).resolve(strict=True)
    run(uc, "--version")
    with tempfile.TemporaryDirectory(prefix="UC setup ") as temp:
        sample = Path(temp) / "hello.uc"
        shutil.copyfile(ROOT / "examples" / "hello.uc", sample)
        run(uc, "check", sample, cwd=temp)
        greeting = run(uc, "run", sample, cwd=temp, capture=True)
        if greeting != "Hello, LeafyPaw\n" * 2 or list(Path(temp).iterdir()) != [sample]:
            raise SystemExit("Unexpected output or generated files in the direct execution check.")
        print(greeting, end="")
    print("Verified UC executable:", uc, flush=True)
    if not studio:
        return
    npm = shutil.which("npm.cmd" if sys.platform == "win32" else "npm")
    if not npm or not shutil.which("node"):
        raise SystemExit("Studio needs Node.js 24 and npm. The CLI is ready.")
    modules = STUDIO / "node_modules"
    if modules.exists() or modules.is_symlink():
        raise SystemExit("Studio dependencies already exist. Use a fresh checkout for --studio "
                         "or verify the existing installation manually. No dependencies removed.")
    run(npm, "ci", cwd=STUDIO)
    run(npm, "test", cwd=STUDIO)
    run(npm, "run", "tauri:build:app", "--", "--ci", cwd=STUDIO)
    print("Studio build succeeded. Start development with npm run tauri:dev in", STUDIO)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--studio", action="store_true", help="also build Studio in a fresh checkout")
    try:
        setup(parser.parse_args().studio)
    except (OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(str(error)) from error
