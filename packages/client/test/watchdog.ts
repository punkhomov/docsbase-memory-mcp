// Test harness only. Product deadlines and simulated clocks keep their own budgets.
export function watchdogMs(local: number): number {
  const ci = [process.env.CI, process.env.GITHUB_ACTIONS].some(
    (value) => value === '1' || value?.toLowerCase() === 'true',
  );
  return ci ? Math.max(local, 5 * 60_000) : local;
}
