import { createSignal } from "solid-js";

export interface Toast {
  id: number;
  message: string;
  baseMessage: string;
  type: "info" | "warn" | "error";
  count: number;
}

const MAX_VISIBLE_TOASTS = 3;

let nextId = 0;
const timers = new Map<number, ReturnType<typeof setTimeout>>();
const [toasts, setToasts] = createSignal<Toast[]>([]);

function scheduleDismiss(id: number, duration: number) {
  const existing = timers.get(id);
  if (existing) clearTimeout(existing);
  timers.set(
    id,
    setTimeout(() => {
      timers.delete(id);
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, duration)
  );
}

function showToast(message: string, type: Toast["type"] = "info", duration = 4000) {
  const existing = toasts().find((t) => t.baseMessage === message && t.type === type);
  if (existing) {
    const nextCount = existing.count + 1;
    setToasts((prev) =>
      prev.map((t) =>
        t.id === existing.id
          ? { ...t, count: nextCount, message: `${t.baseMessage} (×${nextCount})` }
          : t
      )
    );
    scheduleDismiss(existing.id, duration);
    return;
  }

  const id = nextId++;
  setToasts((prev) => {
    const next = [...prev, { id, message, baseMessage: message, type, count: 1 }];
    while (next.length > MAX_VISIBLE_TOASTS) {
      const removed = next.shift();
      if (removed) {
        const tm = timers.get(removed.id);
        if (tm) {
          clearTimeout(tm);
          timers.delete(removed.id);
        }
      }
    }
    return next;
  });
  scheduleDismiss(id, duration);
}

function dismissToast(id: number) {
  const tm = timers.get(id);
  if (tm) {
    clearTimeout(tm);
    timers.delete(id);
  }
  setToasts((prev) => prev.filter((t) => t.id !== id));
}

export { toasts, showToast, dismissToast };
