"""Builds one of the workspace's tool commands and says where its executable is.

The recorder starts these executables directly, not through `cargo run`: stopping cargo would not
stop the program it started.
"""

import json
import subprocess

from sidecar_env import REPO_ROOT


def build_command(package: str, binary: str) -> list[str]:
    return ["cargo", "build", "--quiet", "-p", package, "--bin", binary, "--message-format=json-render-diagnostics"]


def executable(package: str, binary: str, run=subprocess.run) -> str:
    """Builds `binary` of `package` (cached by cargo) and returns the path of its executable."""
    completed = run(build_command(package, binary), cwd=REPO_ROOT, capture_output=True, text=True, check=False)
    if completed.returncode != 0:
        raise RuntimeError(f"building {binary} failed: {completed.stderr.strip()}")
    for line in completed.stdout.splitlines():
        message = json.loads(line) if line.startswith("{") else {}
        if message.get("reason") == "compiler-artifact" and message.get("executable"):
            return message["executable"]
    raise RuntimeError(f"cargo built {binary} but did not say where the executable is")
