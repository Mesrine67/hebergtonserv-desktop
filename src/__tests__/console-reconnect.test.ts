import { expect, test } from "vitest";
import { ConsoleReconnectBudget, RECONNECT_DELAYS_MS } from "@/lib/console-reconnect";

test("reconnect budget grows and stops after five attempts", () => {
  const budget = new ConsoleReconnectBudget();
  expect(Array.from({ length: 5 }, () => budget.next())).toEqual([...RECONNECT_DELAYS_MS]);
  expect(budget.next()).toBeNull();
  expect(budget.next()).toBeNull();
});

test("explicit reset restores the budget without affecting other consoles", () => {
  const a = new ConsoleReconnectBudget();
  const b = new ConsoleReconnectBudget();
  expect(a.next()).toBe(1000);
  expect(a.next()).toBe(2000);
  expect(b.next()).toBe(1000);
  a.reset();
  expect(a.next()).toBe(1000);
  expect(b.next()).toBe(2000);
});
