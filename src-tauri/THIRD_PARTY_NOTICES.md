# Third-Party Notices

This project adapts desktop automation action primitives, layered vision-language planner loops, and dry-run/kill-switch protocol conventions inspired by open-source MIT and Apache-2.0 computer-use agent ecosystems, including:

- **`openSkydive`** (`MIT` License, Anil Chandra Naidu Matcha / openSkydive contributors): Desktop control agent loop, batched action primitives (`click`, `double_click`, `drag`, `type`, `key_combo`, `scroll`, `focus_window`, `wait`), top-center floating command bar & confirm-pill interaction model, voice barge-in steering, and hybrid planner/executor routing conventions.
- **OpenSky / DeskDive / Cua** (`MIT` / `Apache-2.0`): Dry-run bounding preview, action sequence conventions, and `Esc+Esc` kill-switch patterns.

All Windows low-level diff screen capture (`win/capture.rs`), UI Automation extraction (`win/ui_text.rs`), Raw Input monitoring (`win/input_monitor.rs`), input injection (`win/computer_input.rs`), Skydive floating bar & capture exclusion (`win/skydive_bar.rs`, `win/stealth.rs`), overlay preview (`win/overlay.rs`), and DPAPI credential storage (`win/crypto.rs`) are implemented natively in Rust inside Glimpse without external Electron or Python runtimes.
