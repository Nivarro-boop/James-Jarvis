/** Betrag in der kleinsten Währungseinheit (Cent, bei JPY ganze Yen) als lesbarer Preis. */
export function formatCents(cents: number, currency: string): string {
  try {
    const format = new Intl.NumberFormat("de-AT", { style: "currency", currency });
    return format.format(cents / 10 ** (format.resolvedOptions().maximumFractionDigits ?? 2));
  } catch {
    return `${(cents / 100).toFixed(2)} ${currency}`;
  }
}
