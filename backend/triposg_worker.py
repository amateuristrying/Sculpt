"""Dedicated isolated NDJSON worker for experimental TripoSG (CUDA >= 8 GB VRAM).

Speaks Sculpt's versioned NDJSON stdout protocol (protocol=1).
All library logs are redirected to stderr; RMBG-1.4 is bypassed via Sculpt masks;
zero unsolicited network traffic is permitted.
"""
import argparse
import contextlib
import json
import os
from pathlib import Path
import signal
import sys
import threading
import time
import traceback

from sculpt_backend.config import (
    configure_environment,
    is_parent_alive,
    python_platform_info,
    runtime_profile_name,
    runtime_root,
)
from sculpt_backend.protocol import (
    emit,
    emit_accepted,
    emit_error,
    emit_progress,
    emit_result,
)
from sculpt_backend.triposg import check_triposg_environment, generate


def start_parent_watchdog() -> None:
    """Exit if the parent Sculpt desktop process terminates."""
    parent_pid = int(os.environ.get("SCULPT_PARENT_PID", os.getppid()))

    def check_parent() -> None:
        if not is_parent_alive(parent_pid, require_direct_parent=True):
            if os.name == "posix" and os.getpgrp() == os.getpid():
                os.killpg(os.getpgrp(), signal.SIGKILL)
            os._exit(130)

    check_parent()

    def watch_parent() -> None:
        while True:
            time.sleep(0.5)
            check_parent()

    threading.Thread(target=watch_parent, daemon=True).start()


def main() -> int:
    start_parent_watchdog()
    parser = argparse.ArgumentParser()
    parser.add_argument("--request", type=Path)
    parser.add_argument("--probe", action="store_true")
    args = parser.parse_args()
    protocol_stdout = sys.stdout

    root = runtime_root()
    configure_environment(root, offline=True)
    job_id = None
    try:
        with contextlib.redirect_stdout(sys.stderr):
            if args.probe:
                try:
                    info = check_triposg_environment(root, require_cuda=False)
                    emit(
                        "probe",
                        job_id=None,
                        stream=protocol_stdout,
                        engine="triposg",
                        status="experimental_spike",
                        installed=info["installed"],
                        cuda=info["cudaAvailable"],
                        cudaVersion=info["cudaVersion"],
                        cudaDeviceName=info["cudaDeviceName"],
                        vramTotalGb=info["vramTotalGb"],
                        torchVersion=info["torchVersion"],
                        operators=info["operators"],
                        rmbgBypassed=True,
                        runtimeProfile=runtime_profile_name(),
                        **python_platform_info(),
                    )
                except Exception as probe_err:
                    emit(
                        "probe",
                        job_id=None,
                        stream=protocol_stdout,
                        engine="triposg",
                        status="experimental_spike",
                        installed=False,
                        cuda=False,
                        rmbgBypassed=True,
                        message=str(probe_err),
                        runtimeProfile=runtime_profile_name(),
                        **python_platform_info(),
                    )
                return 0

            if args.request is None:
                raise ValueError("A request file is required.")
            request = json.loads(args.request.read_text(encoding="utf-8"))
            job_id = request.get("jobId") or request.get("job_id")
            emit_accepted(job_id=job_id, stream=protocol_stdout)
            send_progress = lambda stage, progress, text: emit_progress(
                stage=stage,
                progress=progress,
                message=text,
                job_id=job_id,
                stream=protocol_stdout,
            )
            result = generate(request, root, send_progress)
            output_path = request.get("outputPath")
            artifacts = [output_path] if output_path else []
            emit_result(metrics=result, artifacts=artifacts, job_id=job_id, stream=protocol_stdout)
        return 0
    except Exception as error:
        traceback.print_exc(file=sys.stderr)
        emit_error(
            message=f"{type(error).__name__}: {error}",
            code="TRIPOSG_WORKER_ERROR",
            job_id=job_id,
            stream=protocol_stdout,
        )
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
