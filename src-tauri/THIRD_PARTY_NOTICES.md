# Third-Party Notices

This project adapts desktop automation action primitives, layered vision-language planner loops, and dry-run/kill-switch protocol conventions inspired by open-source MIT and Apache-2.0 computer-use agent ecosystems, including:

- **OpenSky / DeskDive / OpenSkydive / Cua** (`MIT` / `Apache-2.0`): GUI automation action primitives (`click`, `double_click`, `drag`, `type`, `key_combo`, `scroll`, `focus_window`, `wait`), visual observation turn loop, dry-run bounding preview, and `Esc+Esc` kill-switch conventions.

All Windows low-level screen capture (`win/capture.rs`), UI Automation extraction (`win/ui_text.rs`), Raw Input monitoring (`win/input_monitor.rs`), input injection (`win/computer_input.rs`), overlay preview (`win/overlay.rs`), and DPAPI credential storage (`win/crypto.rs`) are implemented natively in Rust inside Glimpse without external Electron or Python runtimes.
