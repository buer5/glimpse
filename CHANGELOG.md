# Changelog

## 1.0.0

The first stable release. It contains everything below; from here on, version numbers follow semantic versioning, and updates install from inside Glimpse (Settings → 外观与自测, or `/update`).

## 0.4.0

-   **See what the agent changed**: expanding an edit shows removed and added lines in red and green; after each run, the files it changed are listed under the answer with line counts and an **Undo** button.
-   **Run bar**: while the agent works, a line above the composer shows what it is doing, how many steps it has taken, and for how long.
-   **Reminders page**: list, add and cancel reminders from the menu.
-   **Today on the home screen**: an empty chat shows your next reminders.
-   **Edit and resend**: hover over your own message to put it back into the composer.

## 0.3.0

-   Check for updates and install them in one click from GitHub Releases.
-   The installed version is shown in Settings.

## 0.2.0

-   Native tool calling for agents, with the text protocol as a fallback.
-   Repeated lines in replies collapse to one.
-   Short final answers; `/detail` writes out the long version without adding it to the context.
-   Token counts shown in millions (M).
-   The chat follows new output only while you are near the bottom, with an eased scroll.

## 0.1.0

-   Screen-aware chat, the Agents mode with five permission modes, reminders, memory and slash commands.
-   All data in `~/.glimpse`; the API key encrypted with Windows DPAPI.
