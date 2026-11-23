import { useStore } from "../store";
import { PanelLink } from "./PanelLink";

/** Wo das Geld landet. James sieht weder Kontostand noch Bankdaten. */
const accounts = [
  { name: "Algora", hint: "GitHub-Prämien", url: "https://algora.io/user/transactions" },
  { name: "PayPal", hint: "„Geld abbuchen“", url: "https://www.paypal.com/myaccount/wallet" },
  { name: "Stripe", hint: "Auszahlungen", url: "https://dashboard.stripe.com/payouts" },
];

export function PayoutPanel() {
  const enabled = useStore(s => s.settings.tool_permissions?.business !== false && s.settings.tool_permissions?.web !== false);
  if (!enabled) return <p className="panel-note">Aktiviere Business und Web &amp; Wetter für die Auszahlungswege.</p>;
  return <div className="research">
    <p className="panel-note">Ist ein Auftrag bezahlt, liegt das Geld beim Anbieter, der in der Ausschreibung steht. Bei GitHub-Prämien ist das oft Algora. Öffne ihn, melde dich an und überweise es auf dein Bankkonto.</p>
    <ul className="payout-accounts">{accounts.map(account => <li key={account.name}>
      <PanelLink href={account.url}>{account.name} öffnen ↗</PanelLink><small>{account.hint}</small>
    </li>)}</ul>
  </div>;
}
