/**
 * The right-click menu of the panel and the big window: cut, copy, paste and select all, drawn by
 * the app. Shift + right-click still gives the webview's own menu (for inspecting the page).
 */
export function installContextMenu() {
  let menu: HTMLDivElement | null = null;
  const close = () => {
    menu?.remove();
    menu = null;
  };

  document.addEventListener("contextmenu", (e) => {
    if (e.shiftKey || e.defaultPrevented) return;
    e.preventDefault();
    close();
    const target = e.target as HTMLElement;
    const field = target.closest<HTMLInputElement | HTMLTextAreaElement>("input, textarea");
    const editable = Boolean(field && !field.readOnly && !field.disabled) || target.isContentEditable;
    const selected = field ? field.selectionStart !== field.selectionEnd : Boolean(window.getSelection()?.toString());

    const items: { label: string; keys: string; enabled: boolean; run: () => void }[] = [
      { label: "剪切", keys: "Ctrl+X", enabled: editable && selected, run: () => document.execCommand("cut") },
      { label: "复制", keys: "Ctrl+C", enabled: selected, run: () => document.execCommand("copy") },
      {
        label: "粘贴",
        keys: "Ctrl+V",
        enabled: editable,
        run: () => {
          void navigator.clipboard.readText().then((text) => {
            (field ?? target).focus();
            document.execCommand("insertText", false, text);
          });
        },
      },
      {
        label: "全选",
        keys: "Ctrl+A",
        enabled: true,
        run: () => {
          if (field) field.select();
          else document.execCommand("selectAll");
        },
      },
    ];
    if (!items.some((i) => i.enabled && i.label !== "全选") && !editable) return;

    menu = document.createElement("div");
    menu.setAttribute("role", "menu");
    menu.className = "ui-select-menu";
    Object.assign(menu.style, { position: "fixed", zIndex: "10000", width: "168px" });
    for (const item of items) {
      const b = document.createElement("button");
      b.type = "button";
      b.setAttribute("role", "menuitem");
      b.className = "ui-select-option";
      b.disabled = !item.enabled;
      b.innerHTML = `<span></span><span class="font-mono-num text-[10.5px] text-[var(--text-muted)]"></span>`;
      (b.firstChild as HTMLElement).textContent = item.label;
      (b.lastChild as HTMLElement).textContent = item.keys;
      // Keeps the selection: the menu never takes focus.
      b.addEventListener("mousedown", (ev) => ev.preventDefault());
      b.addEventListener("click", () => {
        item.run();
        close();
      });
      menu.appendChild(b);
    }
    document.body.appendChild(menu);
    const { width, height } = menu.getBoundingClientRect();
    menu.style.left = `${Math.min(e.clientX, window.innerWidth - width - 4)}px`;
    menu.style.top = `${Math.min(e.clientY, window.innerHeight - height - 4)}px`;
  });

  document.addEventListener("mousedown", (e) => {
    if (menu && !menu.contains(e.target as Node)) close();
  });
  document.addEventListener("keydown", (e) => e.key === "Escape" && close());
  window.addEventListener("blur", close);
  window.addEventListener("scroll", close, true);
}
