// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { startVisiblePolling } from "./visible-polling";

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

test("polls only when visible, refreshes on resume and cleans up", () => {
  vi.useFakeTimers();
  let visibility: DocumentVisibilityState = "visible";
  vi.spyOn(document, "visibilityState", "get").mockImplementation(() => visibility);
  const refresh = vi.fn();
  const dispose = startVisiblePolling(refresh, 8000);
  try {
    expect(refresh).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(8000);
    expect(refresh).toHaveBeenCalledTimes(2);
    visibility = "hidden";
    document.dispatchEvent(new Event("visibilitychange"));
    vi.advanceTimersByTime(32000);
    expect(refresh).toHaveBeenCalledTimes(2);
    visibility = "visible";
    document.dispatchEvent(new Event("visibilitychange"));
    expect(refresh).toHaveBeenCalledTimes(3);
    vi.advanceTimersByTime(8000);
    expect(refresh).toHaveBeenCalledTimes(4);
  } finally { dispose(); }
  document.dispatchEvent(new Event("visibilitychange"));
  vi.advanceTimersByTime(32000);
  expect(refresh).toHaveBeenCalledTimes(4);
});

test("initially hidden document does not collect until visible", () => {
  vi.useFakeTimers();
  let visibility: DocumentVisibilityState = "hidden";
  vi.spyOn(document, "visibilityState", "get").mockImplementation(() => visibility);
  const refresh = vi.fn();
  const dispose = startVisiblePolling(refresh, 5000);
  try {
    vi.advanceTimersByTime(20000);
    expect(refresh).not.toHaveBeenCalled();
    visibility = "visible";
    document.dispatchEvent(new Event("visibilitychange"));
    expect(refresh).toHaveBeenCalledTimes(1);
  } finally { dispose(); }
});

test("duplicate visibility events do not refresh or postpone the next tick", () => {
  vi.useFakeTimers();
  let visibility: DocumentVisibilityState = "visible";
  vi.spyOn(document, "visibilityState", "get").mockImplementation(() => visibility);
  const refresh = vi.fn();
  const dispose = startVisiblePolling(refresh, 8000);
  try {
    expect(refresh).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(6000);
    document.dispatchEvent(new Event("visibilitychange"));
    expect(refresh).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(2000);
    expect(refresh).toHaveBeenCalledTimes(2);
    visibility = "hidden";
    document.dispatchEvent(new Event("visibilitychange"));
    document.dispatchEvent(new Event("visibilitychange"));
    vi.advanceTimersByTime(16000);
    expect(refresh).toHaveBeenCalledTimes(2);
    visibility = "visible";
    document.dispatchEvent(new Event("visibilitychange"));
    document.dispatchEvent(new Event("visibilitychange"));
    expect(refresh).toHaveBeenCalledTimes(3);
  } finally { dispose(); }
  expect(vi.getTimerCount()).toBe(0);
});

test("a synchronous visibility change during refresh cannot leave a hidden timer", () => {
  vi.useFakeTimers();
  let visibility: DocumentVisibilityState = "visible";
  vi.spyOn(document, "visibilityState", "get").mockImplementation(() => visibility);
  const refresh = vi.fn(() => {
    visibility = "hidden";
    document.dispatchEvent(new Event("visibilitychange"));
  });
  const dispose = startVisiblePolling(refresh, 5000);
  try {
    expect(refresh).toHaveBeenCalledTimes(1);
    expect(vi.getTimerCount()).toBe(0);
    vi.advanceTimersByTime(20000);
    expect(refresh).toHaveBeenCalledTimes(1);
  } finally { dispose(); }
});
