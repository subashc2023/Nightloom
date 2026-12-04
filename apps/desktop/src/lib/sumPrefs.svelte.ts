/**
 * Item 1135: the "math" switch in the composer's options row (where "thinking" stood — his "u can remove the
 * thinking option … replace that w this"). On: a sum ending in `=` shows its answer as ghost text in every text box.
 * Kept in localStorage as the row's other switches are; on by default. Every window (Quick Entry too) reads it.
 */
const KEY = "nightloom.composer.sumAnswers";

export function loadSumAnswers(storage: Pick<Storage, "getItem"> = localStorage): boolean {
  try {
    return storage.getItem(KEY) !== "0";
  } catch {
    return true;
  }
}

export function saveSumAnswers(on: boolean, storage: Pick<Storage, "setItem"> = localStorage): void {
  try {
    storage.setItem(KEY, on ? "1" : "0");
  } catch {
    // best-effort
  }
}

export const sumAnswers = $state({
  on: typeof localStorage === "undefined" ? true : loadSumAnswers(),
});

export function toggleSumAnswers(): void {
  sumAnswers.on = !sumAnswers.on;
  saveSumAnswers(sumAnswers.on);
}

// Another window flipped it (the main window's switch, read by Quick Entry).
if (typeof window !== "undefined") {
  window.addEventListener("storage", (e) => {
    if (e.key === KEY) sumAnswers.on = e.newValue !== "0";
  });
}
