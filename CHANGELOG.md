# Changelog

## [0.5.0] - 2026-12-30

### Added

- Follow links in Preview to jump to a heading or open a nearby Markdown file. A link like `guide.md#setup` takes you to the heading in `guide.md`. If the file is already open, LiltMD reuses its tab.
- Preview opens web and email links in your default apps. It sends local `file:///` links for GIF, PNG, JPEG, WebP, MP4, and WebM files to your browser. Links to programs and network shares stay inactive.
- Select text in Preview and choose **Copy** to copy the rendered text or **Find** to search for it. Drag across a link without opening it, or Shift-click to extend the selection.
- Right-click a document tab to close it, all tabs, or the tabs to its left or right. LiltMD prompts you for each unsaved document. Choose **Cancel** or press `Esc` to leave the remaining tabs open.

### Changed

- Document tabs now sit above the menus. Document and pane tabs share the same height and padding. A full-width underline marks the active tab.

### Fixed

- Preview no longer scrolls past the target heading on long jumps.
- After a fast drag or a second selection in Preview, **Copy** and **Find** use the latest selection.

## [0.4.0] - 2026-12-29

### Added

- LiltMD checks GitHub for stable releases on startup when a check is due. You can skip a version, check manually or turn off automatic checks under **Settings > Updates**. Downloads open in your browser. LiltMD never installs updates automatically.
- Choose Geist, Source Sans 3, or Fira Sans under **Settings > Appearance > Interface font**. Geist is the new default for menus and controls.
- Choose **Settings > Typography > Body typeface > Geist** to use Geist in Visual and Preview without changing the interface font. Spectral remains the document default.

### Changed

- Settings groups related controls by category and moves the category selector to the top in small windows. Shortcut labels follow your platform.

### Performance

- Large files now parse in the background on open and after edits. Find also runs in the background on large documents.
- Source draws long lines in sections. Large tables measure rows as you scroll. In five paired Windows runs, median p90 UI frame time fell from 47.90 to 0.40 ms for a 256 KiB line and from 7.29 to 0.82 ms for a 2,000-row table.

### Fixed

- Save checks for changes on disk even when another editor preserved the file size and timestamp. You can save a copy before deciding which version to keep.
- New recovery drafts preserve the UTF-8 byte-order mark. LiltMD skips malformed drafts and checks for unsaved work in the background.
- An unknown interface font or invalid cached release no longer resets recent files, layouts, or your choice to disable automatic checks.
- Source now handles rapid typing and cursor movement in order in large files. Moving up immediately after typing a multibyte character no longer causes a crash.
- Wide cells in large tables no longer draw over adjacent columns.
- Fira Sans now uses Medium Italic for combined bold and italic text instead of requesting a missing font.
- Linux builds use the patched D-Bus library for RUSTSEC-2026-0724.

## [0.3.0] - 2026-12-28

### Added

- Select text in Source, Visual, or Preview to highlight the matching text in the other panes. Your active pane keeps focus and controls what you copy.
- Selection sync is on by default. Turn it off under **Settings > Workspace > Synchronized selection** without changing synchronized scrolling.

## [0.2.1] - 2026-12-27

### Fixed

- The Windows installer and bundled MIT licence now credit LiltMD Contributors. The licence terms and editor behaviour are unchanged.

## [0.2.0] - 2026-12-27

### Changed

- The default light and dark themes now use soft sage green instead of orange. The app icon matches.
- Large code blocks open faster because LiltMD highlights the visible lines first. Source, tables and the outline skip more work outside the viewport.
- Typing in a large code block in Visual is faster because the editor reuses unchanged lines.
- LaTeX supports stacked annotations and aligned arrays with rules. Mermaid flowcharts wrap long labels and route return arrows around nodes.
- LiltMD reuses layout measurements for unchanged equations and Mermaid diagrams.

### Fixed

- Clicking a code block in Visual places the caret where you clicked instead of at the end, including after blank lines and Windows line endings.
- With Visual and Preview side by side, Preview no longer rebuilds an unchanged code card on every frame while it waits for the latest edit.
- In Visual, dropping a block moves it to the marked gap, even after scrolling. Press Esc to cancel, or focus the handle and use Alt+Up or Alt+Down to move the block.
- Source highlights only the wrapped row that contains the caret. Selecting text hides the row highlight. In large files, a drag now selects from where you pressed the mouse button.
- Selected text and its background have stronger contrast in every built-in theme.
- Preset names no longer disappear as you type. LiltMD asks before replacing a custom layout.
- If a save fails while closing a tab or quitting, LiltMD keeps your work open. Retry the save or choose another destination to finish closing.
- Closing an unedited file no longer deletes a draft you deferred. LiltMD asks before discarding one or all recovery drafts.
- Dialogs fit smaller windows at 130% interface scale. Settings switches expose their labels and state to assistive technology, and dark themes have clearer input borders.

### Downloads

Choose the installer or portable ZIP for Windows x64, the DMG or ZIP for macOS on Apple silicon, or the Debian package or tarball for Linux x64. Windows may warn about the unsigned installer. Apple has not notarized the macOS app.

## [0.1.0] - 2026-12-27

### Editing

- Switch between source, visual editing, and preview without losing your place. All three views share one document and undo history.
- Edit tables, check off tasks, and reorder blocks without changing line endings, front matter, or trailing spaces outside your edits.
- Preview LaTeX math, Mermaid diagrams, and syntax-highlighted code alongside your text.
- Arrange panes side by side or in separate windows. Choose from seven theme sets or load a custom JSON theme.
- Recover unsaved edits after a crash and see when another program changes a file on disk.

### Downloads

- Windows x64: run the installer or extract the portable ZIP.
- macOS on Apple silicon: open the DMG or extract the app from the ZIP.
- Linux x64: install the Debian package or extract the `.tar.gz` archive.

Windows may warn about the unsigned installer. The macOS app is not notarized by Apple.
