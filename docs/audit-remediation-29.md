# Issue #29 remediation

Baseline: 8c57ea96e16a1a31014f95a193e67c34ee94194c. All A01–A109 remain tracked in [Issue #29](https://github.com/lgg/Updainium/issues/29); no issue is closed by this checkpoint. No intermediate CI or release.

## First implementation batch (source changes; tests not executed)

- A62: retain original ignore deadline when the displayed duration was not edited.
- A82/A91: native directory chooser for ordinary Windows installer and supported native-manager install location.
- A83/A84: editor-instance and form-binding guards around native selection/inspection and persistence; disable form during save. Remaining navigation and full interactive verification still required.
- A92/A93: split history reads from mutation eligibility; preserve last public result on page fetch failure; private results cleared before fresh read.
- A101/A102/A103: do not report enabling translation if persistence failed; keep pending dialog on Escape; frequency slider restores committed value on failure. Native model cancellation still open (A24).
- A97: navigation feedback while parent settings operation is busy; child operation lifecycle still open.

## Acceptance

Run focused editorIntegrity regressions and full existing checks only at the authorized final gate. No coverage assertions or native visual verification claimed. Preserve exact platform permissions and all prior tests. Remaining findings include app-lifetime scheduling, download center/queue lifecycle, storage, IPC, package managers, backup durability, self-update, native GUI acceptance and roadmap evidence. See #29 for full criteria. No master merge or release until the consolidated implementation is ready.

## Second implementation batch — appearance

- A77/A78/A79/A87/A90/A94/A95 (partial): explicit persisted Light and true Black presets using existing portable theme manager and Default reset; fixed style layer creation order; safe fallback palette variables, effective color-scheme and contrast foreground for literal root palette; exclude destructive buttons from primary bridge; native package and filter contrast corrections; inert root-only preview, initial loading state. Imported arbitrary CSS recovery, all component contrasts, remote cancellation and rendered platform checks remain open. Built-in name collisions are rejected, never overwrite a local theme. Presets retain existing appearance backup format. New palette tests not executed. No claim of full theme acceptance.

## Third implementation batch — transfer events

- A81/A89: byte percentages only during transfer/paused phase (floor until complete); batch emits attempt-bound transfer events separately from queue counters and routes native progress to owning manager. Added transferPresentation and updateAll regression tests, not executed. Global presentation and route-owned lifetime still open (A80/A01).

## Fourth implementation batch — operation center

- A80 (partial): root-level Downloads and operations panel, current transfer with controls, batch counters, persisted recent history and safe application/installation review handoff. Existing route-owned operation lifetime and navigation guards are deliberately retained pending A01/A80 architecture work; no claim that active transfers can yet survive route destruction. No direct mutation bypass or new installer authority. A54/A55 remain open for complete batch outcomes and selected batch lifecycle. UI not rendered or platform-tested. English labels added, remaining locales use existing fallback until the localization pass.

## Fifth implementation batch — native responsiveness and service review

- A02 (partial): release the shared cache mutex before network and credential operations, retain per-provider rate-budget serialization, recheck public cache after acquiring the budget, reuse clients with separate redirect policies and bound network fallback requests. Full multi-provider integration test remains required.
- A04: move pending native journal read and acknowledgment (including settings lock) to blocking workers, preserving the original lock order and token checks.
- A72 (partial): review systemd NeedDaemonReload, include it in revision and deny runtime actions until manager definition is current; enablement inspection remains available. Added fail-closed regression test. Actual systemd integration remains pending.

## Sixth implementation batch — catalog policy and destructive selection

- A52 (partial): release channel, skip/unskip, version pin and ignore/restore policy use revision-checked durable catalog mutations, not optimistic UI changes. Confirmation feedback is shown only after persistence. Additional concurrent observation and restart tests remain pending.
- A53: selection is intersected with currently visible sources, delete confirmation lists exact repositories and rechecks visibility after confirmation. Added pure selection regression test.
