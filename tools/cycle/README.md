# Run one Beaver Colony improvement cycle

From clean local master, use Python 3.11+, Rust, Git, an interactive graphics session, FFmpeg on PATH or imageio-ffmpeg, and an authenticated agent CLI. Leave the machine awake and the working tree exclusively available for the run.

    python -B tools/cycle/run.py

The default adapter starts a new ephemeral Codex process per assignment. Set BEAVER_AGENT to a JSON argv array for any noninteractive CLI that takes the assignment on stdin, runs in the supplied directory, and returns the final report on stdout. For example, use ["claude","-p"] with appropriate local permissions. Allow web access only for reference research. The workflow depends on filesystem handoffs, independent sessions, shell, image inspection and research access.

## Progress and recovery

Read BeaverCycles/status.json for the active stage, attempt, heartbeat and failure details. The runner updates it every 15 seconds during worker execution. A stale timestamp can indicate an interrupted runner. Windows shows a local desktop alert on terminal errors. The runner does not send remote notifications.

Implementation workers return READY_FOR_CAPTURE after build and focused checks. Only the later video reviewer judges gameplay acceptance. All other workers return COMPLETE. Failed handoffs trigger a fresh worker with the specific error, up to three attempts per stage. Implementation retries inspect existing edits and recheck the build. A worker exceeding 20 minutes without log, output or video growth, 90 minutes total, or five hours total for a recording is terminated and retried.

Each accepted implementation is committed before its report becomes a resume checkpoint. Never fabricate a report to advance a failed stage. Preserve the branch, fix the underlying execution problem and resume using the command below. Retry attempts and gameplay kickbacks have separate limits.

The sibling BeaverCycles directory (override BEAVER_ARCHIVE) holds permanent reports, prompts, logs and the fixed library. Only managed play-0 through play-3 recordings in numeric cycle folders are pruned, oldest first, to retain twelve. Upgrading the dataset is an owner decision. No automatic refresh. Never edit AGENTS.md, GAME_DESIGN.md or docs/IDENTITY.md during a cycle.

## Handoffs

1. Build or iterate the pilot per pilot.md. Independently validate the observation and command boundary. Record a complete rendered playthrough with FPS, stopping at five elapsed years or game over. Use the same starting configuration for verification.
2. Build each missing peer dossier once using library.py. Keep research independent of Beaver Colony. Compare all 24 afresh. The comparison room gets only the recording and reference copies. The weakness room gets the recording and comparison report. Use timestamped evidence and two scores, criticality and complexity. Keep game findings including presentation separate from pilot findings.
3. Implement G1–G5 against the protected identity. Implement P1–P2 separately. Review and commit each stage. Freeze all code for each recording.
4. A fresh reviewer receives only the new video and original weakness checklist. Verify all seven even after a targeted correction. Retry unresolved IDs only, up to three kickbacks. Preserve unresolved findings. Fast-forward local master even if the last verdict still requests corrections. Never push.
5. The final result.md records the local commit and last verdict. An execution error leaves the cycle branch and logs for recovery. Inspect the failed log and resume on that branch with python -B tools/cycle/run.py --resume ID using the numeric directory name. Completed reports are checkpoints. Do not start overlapping cycles.

Blindness is enforced by fresh prompts, separate working directories and restricted inputs. Run with filesystem isolation if the agent requires a hard read boundary. Run long captures as gameplay. Limit any tests to a single thread and twelve seconds.
