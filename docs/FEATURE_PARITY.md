# Mac Treemap → Disk Map

The native app uses the existing Rust engine and controls. Upstream v0.3.1 and the subsequent App Store/signing updates through `477e9b4` are merged.

## Included from upstream

- Progressive treemap, Stop, partial scan results, and per-directory refresh.
- Default exclusion of Desktop, Documents, iCloud Drive and cloud providers.
- Search through saved directories and retained file records, without scanning.
- Interactive, self-contained HTML export of the current view, without scanning.
- Physical disk / APFS ledger and disk usage chart.
- Native small-file summaries, on-demand expansion, Finder actions and dark mode.

## Added by this fork

- Restore the latest map on launch without automatically scanning. Keep one latest cache,
  including stopped results, and checkpoint observed top-level progress during full scans.
- Refresh directories in that same map, with cancellation through the existing Stop control.
- Confirm the target path in a dialog without retyping directory names. Offer Trash or permanent deletion;
  no path/type denylist. Confirmations expire and are validated again against metadata
  and open handles before deleting. Incomplete checks cannot authorize deletion.
- Subtract deleted files/directories from saved totals immediately, without a parent scan.
  Failed or partial deletion leaves affected measurements marked incomplete.
- Revalidate replaced roots, volume identity, interrupted/incomplete results and old caches.
  Do not acknowledge events outside a directory refresh or advance past collected events.
  Dropped/wrapped events and queue overflow require full verification.
- Preserve hard-link ownership across summaries, expansion and repeated directory refreshes.
- Track logical sizes for detailed scans, separate from allocated bytes. Summaries with
  no logical-size measurement display an unknown value rather than a fabricated zero.
- Recover aggregate completeness after a failed child is successfully refreshed. Permission
  errors remain incomplete; single-directory readers can stop between batches or time out.
- Without a usable APFS ledger, leave remaining used space unlocated rather than guessing
  a system share. After deleting the scan root, measure the surviving ancestor's volume.
- Save a latest scan report and timestamped deletion reports under the local cache only.
- Double-click `run.command` to build and run the current local source.

## Scope and validation

Only metadata is scanned. Group summaries still need their first subtree measurement;
internal entries are not stored until expanded. Search covers retained file records, not
all omitted small files. HTML export contains the current bounded view and is read-only.
Logical sizes remain unknown for fast summaries. Cancellation/timeouts are checked between
filesystem calls; they cannot interrupt a kernel call already in progress. Interrupted
snapshots require verification before incremental reuse. Allocated bytes are not a promise
of reclaimable space because of APFS clones, hard links, snapshots and Trash.

Regression checks cover cancellation, latest-cache replacement, sparse files, root/volume
replacement, cached deletion deltas, reviewed-name validation and changed targets, deleted roots,
partial-progress recovery, restored completeness, repeated hard-link refresh and accounting.
Run `cargo test --locked --workspace` and `pnpm build`.

## Upstream merge, 2026-12-14

Retains upstream's compressed LZ4 snapshots, parallel incremental updates, category lenses,
collector, growth baselines, CLI commands, multi-volume controls, native menu and read-only
App Store target. Cache schema is 8 so older fork/upstream records are rejected before
reading their different layouts. The collector likewise confirms the listed targets in a single dialog.
The native source launcher follows the pinned pnpm version (12.4.1) for the new lockfile.
Development builds still omit symbols and unnecessary static/dynamic app libraries.
