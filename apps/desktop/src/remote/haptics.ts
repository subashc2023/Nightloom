/** Item 1048: the Haptics switch in Settings (mock phone 12), kept on this phone. On by default. */
export const HAPTICS_KEY = "nightloom.phone.haptics";

export function hapticsOn(store: Pick<Storage, "getItem"> | null = globalThis.localStorage ?? null): boolean {
  try {
    return store?.getItem(HAPTICS_KEY) !== "off";
  } catch {
    return true;
  }
}

export function setHaptics(on: boolean, store: Pick<Storage, "setItem"> | null = globalThis.localStorage ?? null): void {
  try {
    store?.setItem(HAPTICS_KEY, on ? "on" : "off");
  } catch {
    // Not kept; the default stays.
  }
}
