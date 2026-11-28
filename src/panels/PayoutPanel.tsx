import { useStore } from "../store";
import { PanelLink } from "./PanelLink";
import { StripeAccount, type StripeOverview } from "./StripeAccount";

/** Wo das Geld landet. Nur bei verbundenem Stripe-Konto sieht James Guthaben und Zahlungen, nie Bankdaten. */
const productAccounts = [
  { name: "Dodo Payments", hint: "Planer-Verkäufe, Guthaben und Auszahlungen im Verkäuferkonto", url: "https://app.dodopayments.com" },
  { name: "Etsy", hint: "Verfügbarer Betrag und Überweisungstermin", url: "https://www.etsy.com/your/account/payments" },
];
const accounts = [
  ...productAccounts,
  { name: "Algora", hint: "GitHub-Prämien", url: "https://algora.io/user/transactions" },
  { name: "PayPal", hint: "„Geld abbuchen“", url: "https://www.paypal.com/myaccount/wallet" },
  { name: "Stripe", hint: "Auszahlungen", url: "https://dashboard.stripe.com/payouts" },
];

export function PayoutPanel({ productsOnly = false, initial }: { productsOnly?: boolean; initial?: { stripe?: StripeOverview; stripe_error?: string } }) {
  const enabled = useStore(s => s.settings.tool_permissions?.business !== false && s.settings.tool_permissions?.web !== false);
  if (!enabled) return <p className="panel-note">Aktiviere Business und Web &amp; Wetter für die Auszahlungswege.</p>;
  return <div className="research">
    <p className="panel-note">{productsOnly
      ? "Sobald jemand dein veröffentlichtes Produkt kauft, erfasst die Verkaufsplattform die Zahlung. Dort hinterlegst du dein Auszahlungskonto und siehst, welcher Betrag nach Gebühren verfügbar ist."
      : "Wähle die Plattform, über die du ein Produkt verkauft oder eine Auftragszahlung erhalten hast. Dort siehst du den verfügbaren Betrag und deinen Auszahlungstermin."}</p>
    <ul className="payout-accounts">{(productsOnly ? productAccounts : accounts).map(account => <li key={account.name}>
      <PanelLink href={account.url}>{account.name} öffnen ↗</PanelLink><small>{account.hint}</small>
    </li>)}</ul>
    {!productsOnly && <StripeAccount initial={initial?.stripe} initialError={initial?.stripe_error} />}
  </div>;
}
