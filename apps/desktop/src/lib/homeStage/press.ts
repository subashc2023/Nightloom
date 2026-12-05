/**
 * Item 1175: a Home row that opens on a click (a `div` with `onclick`) opens from the keyboard too. It joins the Tab
 * order, says it is a button, and Enter or Space on the row itself clicks it — never a key meant for a control inside
 * it (a button, the reply box), which has its own.
 */
export function press(node: HTMLElement) {
  if (!node.hasAttribute("tabindex")) node.tabIndex = 0;
  if (!node.hasAttribute("role")) node.setAttribute("role", "button");
  const key = (e: KeyboardEvent) => {
    if (e.target !== node || e.defaultPrevented || e.isComposing) return;
    if (e.key !== "Enter" && e.key !== " ") return;
    e.preventDefault();
    node.click();
  };
  node.addEventListener("keydown", key);
  return { destroy: () => node.removeEventListener("keydown", key) };
}
