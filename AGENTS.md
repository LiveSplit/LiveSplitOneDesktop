# Working agreement

LiveSplit One is a cross-platform speedrun timer (Windows, macOS, Linux on X11
and Wayland) built on its own Skia-based GUI framework. Everything below applies
to every change. The numbered rules are the ground rules; the sections after
them describe patterns that commonly go wrong and how to avoid them.

Existing code does not always meet these rules. Follow the rules, not local
precedent: never copy a pattern just because it already exists somewhere else in
the repository.

## Ground rules

1. It is extremely important to add comments, especially to explain why a
   certain piece of code is implemented in a certain way or why a certain design
   decision was made. This is crucial for future maintainers of the codebase, as
   it helps them understand the reasoning behind the implementation and makes it
   easier for them to make informed decisions when modifying the code in the
   future. You may even write entire paragraphs of comments if you think it is
   necessary to explain the code and the reasoning behind it. The more detailed
   and comprehensive the comments are, the better it is for future maintainers
   of the codebase.
2. Prefer cargo clippy over cargo check
3. Always be mindful of performance, especially in hot code paths.
4. When debugging a problem, it tends to be better to add logging around the
   affected areas to make sure you understand the problem, before attempting a
   fix.
5. All application-owned UI text (including placeholders, accessibility labels,
   dialog errors, and file filters) must use `src/localization/mod.rs` and provide
   translations in every language module. Keep the language matches exhaustive;
   never add a wildcard or an English fallback for missing labels. GUI widgets
   must accept localized text from their caller instead of supplying English
   defaults. Preserve user/module-provided content and technical identifiers.
   Match each language file's established terminology and punctuation, including
   its apostrophe and quotation styles; do not introduce typographic changes.

## Architecture and layering

- Give each module, type and function a cohesive responsibility. Split code
  when it combines independently changing concerns; do not split merely because
  its description contains "and".
- Dependencies point from higher-level policy toward lower-level facilities.
  Lower layers must not depend on concrete higher-layer implementations. Put
  shared contracts in an appropriate lower layer and invert dependencies through
  narrow traits or injected callbacks. Keep the resulting dependency graph
  acyclic.
- Keep domain logic (parsing, validation, workflows, state machines,
  persistence) out of UI code. It must be testable without a window, a GPU or a
  display.
- Prefer narrow, typed seams over wide ones. Do not grow a trait, enum or struct
  into a catch-all that every subsystem shares. Give each subsystem its own
  message/command type and translate at the boundary.
- Repeated dispatch over the same variants is a signal to centralize behavior.
  Keep closed enums when they model the domain well; introduce traits or
  registries when independent implementations or extensibility justify them.
- Make invalid states unrepresentable. Model multi-step flows as enums or state
  machines rather than as booleans and `Option`s that must be kept consistent
  by hand.
- In the application binary crate, use only private items or `pub`. In library
  crates, use private items, `pub(crate)` for crate-internal APIs, or `pub` for
  public APIs. Do not use `pub(super)`, `pub(self)` or `pub(in path)`; prefer a
  clear public boundary over visibility tied to a particular module hierarchy.
- Group imports by their root (`std`, an external crate, `crate`, `super`, or
  `self`) and nest shared prefixes in one use tree. Do not split one dependency's
  imports into many separate statements. Use stable `cargo fmt`; do not add a
  nightly toolchain requirement or unstable rustfmt configuration. Stable rustfmt
  preserves nested imports, so maintain the grouping when editing them. Preserve
  separate groups where cfg attributes, visibility or explanatory comments
  require distinct treatment. When importing both a module and items from it,
  use `module::{self, ItemA, ItemB}`. Do not leave parallel entries such as
  `module, module::{ItemA, ItemB}`, including inside a larger nested use tree.
- Prefer crate-relative imports for project code. If a file already imports
  from `crate`, fold `super`/`self` imports into the same crate-relative tree
  rather than mixing path styles. Short relative imports are fine in a small,
  self-contained module with no crate-relative imports.
- Import long paths used in expressions and type annotations. Choose a binding
  that stays unambiguous in the surrounding code: import distinct types by name,
  but keep generic functions qualified by their meaningful module (`fs::write`,
  not a bare `write`). Reuse existing aliases and avoid importing so deeply that
  a call's purpose or subsystem becomes unclear. Prefer importing a shared parent
  with `self` and using its natural module path (`windows::present`) over aliases
  that flatten that path (`windows_present`); use aliases when they resolve a
  real naming conflict or give a domain type a clearer name.
- Use blank lines to separate logical steps inside a block. Give substantial
  multiline statements and control-flow blocks (`if`, `match`, `for`, `while`,
  and `loop`) room before and after them when adjacent code performs a different
  step. Keep closely related short statements together; do not insert blank
  lines mechanically between every statement or inside one cohesive operation.
- Separate adjacent function and method definitions with a blank line, including
  short helpers and trait implementations. Keep their documentation and
  attributes attached to the definition they describe.
- Name child modules and APIs for the information they add to their namespace.
  Avoid repeating words already implied by the hierarchy, such as
  `widgets::DropdownWidget`; prefer `widgets::Dropdown`. Import self-describing
  types directly, and retain module qualification for generic names that need
  context. Choose names by responsibility rather than mechanically stripping
  words until a name becomes vague. Keep existing API renames in a separate,
  behavior-preserving change.
- Use `mod.rs` module layout consistently. Only `mod.rs`, `lib.rs` and `main.rs`
  may declare submodules loaded from separate files. Inline test modules may
  remain in any Rust source file. A module that gains file-backed children moves
  from `name.rs` to `name/mod.rs`; keep its child files under `name/` and update
  relative fixture/module paths when moving it.

## Global and hidden state

- Do not add process-global mutable state: `static` with interior mutability,
  `thread_local!`, or "current X" singletons. Pass dependencies explicitly
  through constructors or context parameters. If a global is truly unavoidable,
  isolate it behind a narrow API in one module and document why.
- Do not communicate between components through hidden channels (thread-locals,
  global queues, side effects of drawing). Use return values or explicit,
  injected handles so data flow is visible in signatures and testable.
- Immutable constant data (palettes, lookup tables) may be `const`/`static`.

## Platform-specific code

- Confine OS- and window-system-specific implementation and policy to dedicated
  backends (one module or folder per backend) behind common interfaces. Audit
  `cfg` attributes, `cfg!` expressions, native handles and platform APIs, not
  just `target_os`. Module selection, target dependency declarations, build
  scripts and platform tests may contain necessary target conditions. Ordinary
  feature/test gating and representation-specific conditions (for example byte
  order) belong with the responsibility they control. Do not scatter
  `#[cfg(x)] fn f` / `#[cfg(not(x))] fn f` pairs through widgets, runtime or
  application code, and never duplicate a platform helper.
- Detect capabilities at runtime inside the backend (for example the display
  protocol) rather than guessing at compile time in shared code.
- Platforms differ in focus, window ownership, popups, transparency, scaling and
  input methods. Never change one platform's behavior as a side effect of a
  change aimed at another. Keep each workaround inside its backend with a
  comment stating the symptom, the affected platform/compositor/version, a link
  to the upstream issue if there is one, and when it can be removed.
- Windows is the maintainer's active desktop. Ordinary builds and windowless
  tests may run without asking, but obtain fresh scoped approval before Windows
  computer use or desktop tests that open/focus windows or otherwise disrupt
  that session. Linux builds, tests and interactive validation (including native
  Wayland and X11/XWayland) are pre-authorized; do not wait for approval to run
  them. macOS remains maintainer-verified unless asked. State in your summary
  whenever a change touches non-Windows code paths.

## Size, duplication and dead weight

- Keep files and functions reviewable. Roughly 800 lines per file or 100 per
  function triggers a responsibility review, not mandatory splitting. Extract
  when a coherent boundary exists; do not force unrelated refactoring into a
  small fix, and do not split cohesive tables or algorithms solely to meet a
  line count.
- Search for existing helpers and abstractions before adding code. Repeated
  logic should trigger a review for a shared implementation at the lowest
  suitable layer. Consolidate when semantics and ownership match; do not create
  a broad abstraction merely because code looks similar.
- `#[allow(...)]` needs a justification comment and the narrowest scope. Fix
  warnings, including deprecations, instead of silencing them, and never use
  `allow` to hide duplication or a pending migration.
- Do not add dead or commented-out code. New `TODO`/`FIXME` notes must describe
  the problem, why it remains and the intended direction where known. Read
  nearby notes when changing code; resolve related issues within the authorized
  scope and record unrelated issues separately. Pure relocation steps preserve
  existing comments and do not include incidental fixes.
- No magic numbers or strings. Name constants and document their unit and why
  they have that value (timeouts, paddings, OS constants). Prefer typed values
  (enums, newtypes, `Duration`) over bare numbers, strings and IDs.

## Safety and error handling

- Keep application-owned FFI and unsafe operations small and confined to focused
  modules at the appropriate layer. Expose safe APIs when their implementations
  enforce the required invariants; otherwise document the caller's safety
  obligations explicitly. Every `unsafe` block and `unsafe impl` needs a
  `// SAFETY:` comment; `unsafe fn`s need a `# Safety` contract. Document
  ownership, thread affinity, callback lifetime and teardown order wherever
  relevant (prefer RAII/`Drop`).
- Handle recoverable runtime failures (I/O, OS calls, invalid user data and
  legitimately absent state) as errors: propagate them, report them to the user
  where actionable, or degrade gracefully with diagnostics. Do not turn them
  into panics with `unwrap()`/`expect()`.
- `expect` is appropriate for genuine invariants; its message must explain the
  invariant. A poisoned lock signals that an earlier panic crossed the lock,
  potentially leaving protected state inconsistent. Keeping an `expect` at that
  boundary is valid; do not mechanically recover with `into_inner`, clear poison,
  or present poisoning as an ordinary user error. Fix a recoverable failure at
  the original panic site instead. Recover poisoned state only when a specific,
  documented invariant makes continuing safe. Test assertions may use
  `unwrap()`/`expect()` for fixture setup and expected outcomes.
- Do not silently swallow actionable errors (`let _ =`, `.ok()`). Log or surface
  them, and localize anything shown to users (rule 5).
- Keep lock and `RefCell` borrow scopes short. Do not hold synchronous locks or
  dynamic borrows across `.await` points or callbacks that may reenter the same
  state. Async locks may span await points only when the protected protocol
  requires it and the scope is documented. Explicit UI-thread handles such as
  `Rc<RefCell<_>>` are allowed: document ownership, avoid strong reference
  cycles and preserve UI-thread confinement. Document lock ordering.

## Performance

- Keep unchanged steady-state drawing, layout and hit testing free of avoidable
  allocation, collection cloning and recomputation. Reuse cached storage and
  validate caches without copying their contents. Allocations required by actual
  content changes or external protocols must have a documented, bounded cost.
  Request redraws only for visible changes or active animation (redrawing the
  whole surface is fine when the presentation contract requires it), and never
  request continuous frames while idle.
- When changing a hot path, measure or reason explicitly about the cost before
  and after. Do not trade frame-pacing correctness for simplicity without saying
  so.

## Tests, verification and refactoring

- Add `#[track_caller]` to test helpers that can panic, including helpers that
  assert, unwrap fixture results, or call other panicking helpers. Propagate the
  caller location through helper layers so failures point to the test case
  instead of shared assertion or fixture code. Value-only constructors without
  panicking operations do not need the attribute.
- Every behavior change or bug fix gets a test at the lowest level that can
  express it (pure logic, then widget-level without a window, then full
  desktop). Tests that need a desktop, GPU or network are
  `#[ignore = "reason"]`, so the default test run is hermetic. Do not hard-code
  one language in tests that assert user-visible text unless that is the point.
- Before finishing, `cargo clippy --workspace --all-targets` reports no new
  warnings, `cargo test --workspace` passes, and the code is rustfmt-formatted.
  `cargo fmt --all -- --check` must pass on the stable toolchain. Do not reformat
  unrelated code in the same change.
- Refactors preserve behavior. Keep pure moves and renames (no logic edits)
  separate from logic changes so each can be reviewed on its own. When moving
  code, move its comments with it: they often record hard-won platform edge
  cases and must never be dropped. Record unrelated bugs you find instead of
  fixing them inside a refactor.
- Leave the workspace building and passing tests after every step.

## Documentation

- Start every module with a `//!` comment saying what it owns, what it
  deliberately does not own, and which invariants callers must uphold. Document
  public items by their contract and edge cases, not by restating their name.
- Comment why (rejected alternatives, platform quirks, ordering constraints,
  invariants), not what.
- Keep source comments independent of temporary project plans. Do not mention
  refactoring phases, work-item identifiers or temporary plan files; describe the
  code's responsibilities, constraints and unresolved technical problems directly.
- Update design documents (for example the rendering notes) in the same change
  that alters the behavior they describe.

## Dependencies

- Fix dependency bugs in the dependency itself, on our fork when necessary.
  Never add application or GUI-framework workarounds for a dependency defect.
  Investigate which crate owns the failure, make the correction there and test
  it at that boundary. Keep legitimate application policy separate from defects
  in the APIs implementing it; use the cleanest ownership boundary instead of
  compensating for broken behavior in a caller.
- Crates that abstract an operating system facility (windowing, dialogs,
  clipboard, presentation and similar) are a convenience, not a requirement.
  When one's model conflicts with ours on a platform, so that using it there
  would take workarounds rather than a fix, weigh changing it on a fork
  against implementing that platform's backend ourselves on the native APIs,
  as the Windows backend does instead of using winit. Such a crate may serve
  some platforms and not others. An ordinary defect, such as a missing error
  check, is no such conflict: fix it in the crate as the previous rule says,
  rather than replacing the crate to avoid the fix.
- Declare dependencies shared by several crates at the workspace level. Do not
  commit machine-local `path` or `[patch]` overrides. Pin forks to exact git
  revisions and explain why in `Cargo.toml`. A dependency on an upstream branch
  requires a documented, maintainer-approved update policy and a committed
  `Cargo.lock`. Run build, Clippy and test gates with `--locked`, and review
  dependency identity and feature changes separately from refactoring. Prefer
  dependencies already in the tree and justify additions.

## UI framework conventions

- The caller configures a widget: text, localized labels, styles and colors are
  passed in (rule 5), not looked up from ambient state inside widget logic.
- A widget handles its own events and reports results through return values. It
  does not reach into runtime internals or other widgets. Shared behavior (focus
  traversal, child dispatch, hit testing, accessibility routing, layout caching)
  lives in one reusable place instead of being re-implemented per widget.
- Accessibility and keyboard operation are part of a widget, not an afterthought:
  every user action must have keyboard access and appropriate accessible
  semantics, and interactive controls get accessible names and roles where
  applicable. Composite controls may manage focus internally; decorative parts
  and subcontrols need not each become separate tab stops.
- Popup, dialog and window lifecycles are explicit: who owns whom, who closes
  whom and who receives focus must be visible in the code, not implied by hidden
  queues or flags.

## Commits

- Write a short imperative summary line (about 72 characters at most), then a
  prose body explaining what changed and why: the problem or motivation, the
  chosen design and, where it matters, rejected alternatives, any user-visible
  or platform-specific behavior change, and what a reviewer should check.
- Wrap prose body paragraphs at 72 columns. Keep URLs, code and other tokens
  intact when wrapping would make them harder to use.
- Keep one logical change per commit. Pure moves and renames stay separate from
  logic changes. Squash work-in-progress commits before asking for review.
- Do not add `Co-authored-by` or other tool or agent trailers. Keep plan
  identifiers, step numbers, test counts and validation logs out of messages.
- Never commit plans, progress logs or validation reports. Keep them outside the
  repository.
